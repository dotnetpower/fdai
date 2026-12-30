// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_routes::build_lifecycle_hub_router_with_state;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;

#[test]
fn bootstrap_matrix_enforces_2x2_same_region_compatibility() {
    let a = validate_bootstrap_matrix("aca", "managed", "production", "westus3").unwrap();
    assert_eq!(a.runtime_platform, "container-apps");
    assert_eq!(a.database_placement, "postgres-flex");

    let b = validate_bootstrap_matrix("aca", "self-hosted", "test", "koreacentral").unwrap();
    assert_eq!(b.runtime_platform, "container-apps");
    assert_eq!(b.database_placement, "postgres-aca");
    assert_eq!(b.deployment_mode, "test");

    let aca_default = validate_bootstrap_matrix("aca", "", "production", "koreacentral").unwrap();
    assert_eq!(aca_default.runtime_platform, "container-apps");
    assert_eq!(aca_default.database_placement, "postgres-aca");

    let aks_default = validate_bootstrap_matrix("aks", "", "production", "koreacentral").unwrap();
    assert_eq!(aks_default.runtime_platform, "aks");
    assert_eq!(aks_default.database_placement, "postgres-flex");

    let c = validate_bootstrap_matrix("aks", "self-hosted", "production", "koreacentral").unwrap();
    assert_eq!(c.runtime_platform, "aks");
    assert_eq!(c.database_placement, "postgres-aks");

    let d = validate_bootstrap_matrix("aks", "postgres-flex", "production", "westus3").unwrap();
    assert_eq!(d.database_placement, "postgres-flex");

    assert_eq!(
        validate_bootstrap_matrix("aks", "postgres-aca", "production", "westus3").unwrap_err(),
        "postgres_aca_requires_container_apps_runtime"
    );
    assert_eq!(
        validate_bootstrap_matrix("container-apps", "postgres-aks", "production", "westus3").unwrap_err(),
        "postgres_aks_requires_aks_runtime"
    );
    assert_eq!(
        validate_bootstrap_matrix("vm", "managed", "production", "westus3").unwrap_err(),
        "unsupported_runtime_platform"
    );
    assert_eq!(
        validate_bootstrap_matrix("aks", "managed", "production", "westus3; rm -rf /").unwrap_err(),
        "invalid_azure_region"
    );
    assert!(validate_release_hub_url("https://hub.msfdai.com").is_ok());
    assert!(validate_release_hub_url("http://127.0.0.1:8022").is_ok());
}

#[test]
fn bootstrap_status_inherits_hub_release_endpoint_and_canonical_releases() {
    let st_customer = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", false);
    let st_vendor = LifecycleHubState::open_ephemeral_with_dev_channel("https://hub.msfdai.com", true);
    for st in [&st_customer, &st_vendor] {
        let mut g = st.data.write().unwrap();
        g.release_connection.endpoint = String::from("https://hub.msfdai.com");
        g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
            revision: 9,
            sha256: String::from("abc"),
            expires_at: String::from("2026-12-31T00:00:00Z"),
            channels: std::collections::BTreeMap::new(),
            releases: vec![crate::hub_state::AcceptedCatalogRelease {
                release_id: String::from("0.5.1"),
                channels: vec![String::from("RELEASE"), String::from("DEV"), String::from("RELEASE_CANDIDATE")],
                digest: String::from("dig-051"),
                source_commit: String::from("commit-051"),
                platform_tag: String::from("v0.5.1"),
                schema_target: Some(1),
                schema_range: None,
                images: Vec::new(),
                source_registry: None,
                recalled: false,
                recall_notices: Vec::new(),
            }],
        });
    }
    let session = new_bootstrap_session(BootstrapDefaults::from_env());
    let customer_payload = render_status_payload(&session, &st_customer);
    assert_eq!(customer_payload["guided_profile"]["release_hub_url"], "https://hub.msfdai.com");
    assert_eq!(customer_payload["dev_channel_enabled"], false);
    assert_eq!(
        customer_payload["available_releases"][0]["channels"],
        json!(["RELEASE_CANDIDATE", "RELEASE"])
    );

    let vendor_payload = render_status_payload(&session, &st_vendor);
    assert_eq!(vendor_payload["dev_channel_enabled"], true);
    assert_eq!(vendor_payload["available_releases"][0]["release_id"], "0.5.1");
    assert_eq!(vendor_payload["available_releases"][0]["platform_tag"], "v0.5.1");
    assert_eq!(
        vendor_payload["available_releases"][0]["channels"],
        json!(["DEV", "RELEASE_CANDIDATE", "RELEASE"])
    );
    assert!(validate_release_hub_url("http://evil.example.com").is_err());
}

#[test]
fn plan_details_include_same_region_and_cli_equivalence() {
    let sel = validate_bootstrap_matrix("aks", "self-hosted", "test", "koreacentral").unwrap();
    let details = build_bootstrap_plan_details(&sel, "https://hub.msfdai.com");
    assert!(details.iter().any(|l| l.contains("k8s-postgres-statefulset.yaml")));
    assert!(details.iter().any(|l| l.contains("Resource group: rg-fdai-aks-koreacentral")));
    assert!(details.iter().any(|l| l.contains("--runtime aks --database self-hosted --region koreacentral --resource-group rg-fdai-aks-koreacentral")));
}

#[test]
fn resource_group_validation_and_default_naming_work() {
    assert_eq!(validate_azure_resource_group("").unwrap(), "");
    assert_eq!(validate_azure_resource_group("  rg-fdai-prod_01(kr) ").unwrap(), "rg-fdai-prod_01(kr)");
    assert!(validate_azure_resource_group("rg-ends-with-dot.").is_err());
    assert!(validate_azure_resource_group("rg..traversal").is_err());
    assert!(validate_azure_resource_group("rg with space").is_err());
    assert!(validate_azure_resource_group(&"a".repeat(91)).is_err());

    let auto_no_sub = default_resource_group_name("container-apps", "westus3", None);
    assert_eq!(auto_no_sub, "rg-fdai-aca-westus3");
    let auto_with_sub = default_resource_group_name("container-apps", "westus3", Some("sub-1234"));
    assert!(auto_with_sub.starts_with("rg-fdai-aca-westus3-"));
    assert_eq!(auto_with_sub.len(), "rg-fdai-aca-westus3-".len() + 6);
}

#[tokio::test]
async fn bootstrap_router_enforces_sec_fetch_csrf_replay_nonce_and_strict_decision() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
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
            let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
            (status, bytes)
        }
    };

    // Cross-site Sec-Fetch-Site is rejected on /setup/api/status with 403
    let (st_xsite, _) = send("GET", "/setup/api/status", vec![("sec-fetch-site", "cross-site".to_string())], None).await;
    assert_eq!(st_xsite, StatusCode::FORBIDDEN);

    // Fetch status and CSRF token
    let (st_status, status_bytes) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(st_status, StatusCode::OK);
    let st_json: Value = serde_json::from_slice(&status_bytes).unwrap();
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();

    // Missing CSRF is rejected fail-closed with 403
    let (st_nocsrf, _) = send(
        "POST",
        "/setup/api/actions",
        vec![],
        Some(r#"{"action":"install","payload":{"runtime_platform":"aks"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_nocsrf, StatusCode::FORBIDDEN);

    // Incompatible 2x2 matrix (aks + postgres-aca) is rejected with 422
    let (st_bad, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"install","payload":{"runtime_platform":"aks","database_placement":"postgres-aca"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_bad, StatusCode::UNPROCESSABLE_ENTITY);

    // Invalid resource group is rejected with 422
    let (st_bad_rg, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","resource_group":"bad rg name!"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_bad_rg, StatusCode::UNPROCESSABLE_ENTITY);

    // Valid 2x2 matrix with custom resource group creates nonce-bound review
    let (st_ok, rev_bytes) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","resource_group":"rg-fdai-custom-kr","deployment_mode":"test"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK);
    let rev_json: Value = serde_json::from_slice(&rev_bytes).unwrap();
    assert_eq!(rev_json["review"]["target"]["resource_group"], "rg-fdai-custom-kr");
    assert_eq!(rev_json["review"]["target"]["resource_group_mode"], "custom");
    let req_id = rev_json["request_id"].as_str().unwrap().to_string();
    let rev_id = rev_json["review"]["id"].as_str().unwrap().to_string();
    let digest = rev_json["review"]["digest"].as_str().unwrap().to_string();
    let confirm = rev_json["review"]["confirmation_required"].as_str().unwrap().to_string();

    // Overwriting a pending review without reset returns 409 review_already_pending
    let (st_dup, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"install","payload":{"runtime_platform":"aks","database_placement":"postgres-aks"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT);

    // Non-boolean approved is rejected with 422
    let (st_nonbool, _) = send(
        "POST",
        "/setup/api/decisions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(format!(r#"{{"approved":"yes","request_id":"{req_id}","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
    )
    .await;
    assert_eq!(st_nonbool, StatusCode::UNPROCESSABLE_ENTITY);

    // Mismatched request_id is rejected with 409
    let (st_badreq, _) = send(
        "POST",
        "/setup/api/decisions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(format!(r#"{{"approved":true,"request_id":"req-wrong","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
    )
    .await;
    assert_eq!(st_badreq, StatusCode::CONFLICT);

    // Exact request_id + review_id + digest + confirmation succeeds
    let (st_done, done_bytes) = send(
        "POST",
        "/setup/api/decisions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(format!(r#"{{"approved":true,"request_id":"{req_id}","review_id":"{rev_id}","digest":"{digest}","confirmation":"{confirm}"}}"#)),
    )
    .await;
    assert_eq!(st_done, StatusCode::OK);
    let done_json: Value = serde_json::from_slice(&done_bytes).unwrap();
    assert_eq!(done_json["phase"], "working");
    assert_eq!(done_json["last_decision"]["approved"], true);
    assert_eq!(done_json["last_decision"]["resource_group"], "rg-fdai-custom-kr");

    // Reset + second install with empty resource_group falls back to auto-generated default and DIFFERENT nonce-bound digest
    let (st_reset, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"reset","payload":{}}"#.to_string()),
    )
    .await;
    assert_eq!(st_reset, StatusCode::OK);
    let (st_ok2, rev_bytes2) = send(
        "POST",
        "/setup/api/actions",
        vec![("x-fdai-csrf", csrf.clone())],
        Some(r#"{"action":"install","payload":{"runtime_platform":"container-apps","database_placement":"postgres-aca","region":"koreacentral","resource_group":"","deployment_mode":"test"}}"#.to_string()),
    )
    .await;
    assert_eq!(st_ok2, StatusCode::OK);
    let rev_json2: Value = serde_json::from_slice(&rev_bytes2).unwrap();
    assert_eq!(rev_json2["review"]["target"]["resource_group"], "rg-fdai-aca-koreacentral");
    assert_eq!(rev_json2["review"]["target"]["resource_group_mode"], "auto");
    let digest2 = rev_json2["review"]["digest"].as_str().unwrap();
    assert_ne!(digest2, digest);

    // Approve second plan and verify bounded dry-run execution finishes cleanly without mutating Azure
    let req2 = rev_json2["request_id"].as_str().unwrap();
    let rev2 = rev_json2["review"]["id"].as_str().unwrap();
    let conf2 = rev_json2["review"]["confirmation_required"].as_str().unwrap();
    let (st_exec, exec_bytes) = send(
        "POST",
        "/setup/api/decisions",
        vec![("x-fdai-csrf", csrf)],
        Some(format!(
            r#"{{"approved":true,"request_id":"{req2}","review_id":"{rev2}","digest":"{digest2}","confirmation":"{conf2}"}}"#
        )),
    )
    .await;
    assert_eq!(st_exec, StatusCode::OK);
    let mut final_status: Value = serde_json::from_slice(&exec_bytes).unwrap();
    assert_eq!(final_status["execution"]["dry_run"], true);
    assert_eq!(final_status["execution"]["resource_group"], "rg-fdai-aca-koreacentral");
    for _ in 0..600 { // up to 30 s for a busy CI machine; ends with the dry run
        if final_status["execution"]["status"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let (_, polled) = send("GET", "/setup/api/status", vec![], None).await;
        final_status = serde_json::from_slice(&polled).unwrap();
    }
    assert_eq!(final_status["execution"]["status"], "succeeded");
    assert_eq!(final_status["execution"]["exit_code"], 0);
    assert_eq!(final_status["phase"], "unverified");
    assert_eq!(final_status["deployment_ready"], false);
    assert!(final_status["execution"]["log_tail"]
        .as_str()
        .unwrap_or("")
        .contains("rg-fdai-aca-koreacentral"));

    // Preflight, redacted logs, rollback-plan, and safe abort confirmation guard
    let (st_pf, pf_bytes) = send("GET", "/setup/api/preflight", vec![], None).await;
    assert_eq!(st_pf, StatusCode::OK);
    let pf_json: Value = serde_json::from_slice(&pf_bytes).unwrap();
    assert_eq!(pf_json["ready_for_plan"], true);
    assert!(pf_json["checks"].as_array().is_some_and(|a| a.len() >= 4));

    let (st_logs, logs_bytes) = send("GET", "/setup/api/logs?level=all", vec![], None).await;
    assert_eq!(st_logs, StatusCode::OK);
    let logs_json: Value = serde_json::from_slice(&logs_bytes).unwrap();
    assert_eq!(logs_json["redacted"], true);
    assert!(logs_json["entries"].as_array().is_some_and(|a| !a.is_empty()));

    let (st_rb, rb_bytes) = send("GET", "/setup/api/rollback-plan", vec![], None).await;
    assert_eq!(st_rb, StatusCode::OK);
    let rb_json: Value = serde_json::from_slice(&rb_bytes).unwrap();
    assert_eq!(rb_json["destructive_auto_delete"], false);

    let (_, st_latest) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf_latest = serde_json::from_slice::<Value>(&st_latest).unwrap()["csrf_token"]
        .as_str()
        .unwrap()
        .to_string();

    // Wrong abort confirmation rejected with 422
    let (st_bad_abort, _) = send(
        "POST",
        "/setup/api/abort",
        vec![("x-fdai-csrf", csrf_latest.clone())],
        Some(r#"{"confirmation":"cancel"}"#.to_string()),
    )
    .await;
    assert_eq!(st_bad_abort, StatusCode::UNPROCESSABLE_ENTITY);

    // Exact ABORT confirmation transitions to interrupted and returns rollback checklist
    let (st_abort, abort_bytes) = send(
        "POST",
        "/setup/api/abort",
        vec![("x-fdai-csrf", csrf_latest)],
        Some(r#"{"confirmation":"ABORT"}"#.to_string()),
    )
    .await;
    assert_eq!(st_abort, StatusCode::OK);
    let abort_json: Value = serde_json::from_slice(&abort_bytes).unwrap();
    assert_eq!(abort_json["aborted"], true);
    assert_eq!(abort_json["status"]["phase"], "interrupted");

    srv.abort();
}

#[tokio::test]
async fn resource_group_validation_preflight_and_rollback_stay_aligned_with_deploy_script() {
    // Leading hyphen (CLI option injection) must fail in both Rust and Bash.
    assert!(validate_azure_resource_group("-leading-hyphen").is_err());
    assert!(validate_azure_resource_group("rg-fdai(prod)").is_ok());

    let script = crate::hub_bootstrap_exec::resolve_deploy_script_path().expect("deploy script");
    let ok_out = tokio::process::Command::new("bash")
        .arg(&script)
        .args(["--runtime", "aca", "--database", "self-hosted", "--region", "westus3", "--resource-group", "rg-fdai(prod)", "--dry-run"])
        .output()
        .await
        .expect("run dry-run with parens rg");
    assert!(ok_out.status.success(), "stderr: {}", String::from_utf8_lossy(&ok_out.stderr));
    let ok_stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(ok_stdout.contains("resource_group   : rg-fdai(prod)"), "stdout: {ok_stdout}");

    let bad_out = tokio::process::Command::new("bash")
        .arg(&script)
        .args(["--runtime", "aca", "--database", "self-hosted", "--region", "westus3", "--resource-group", "-leading-hyphen", "--dry-run"])
        .output()
        .await
        .expect("run dry-run with leading hyphen rg");
    assert!(!bad_out.status.success(), "leading hyphen RG must be rejected by deploy script");

    // Preflight and rollback-plan must surface the configured custom resource group.
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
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
            (status, bytes)
        }
    };

    let (_, st_bytes) = send("GET", "/setup/api/status", vec![], None).await;
    let st: Value = serde_json::from_slice(&st_bytes).unwrap();
    let csrf = st["csrf_token"].as_str().unwrap().to_string();

    let (cfg_status, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", format!("http://127.0.0.1:{port}")), ("x-fdai-csrf", csrf)],
        Some(json!({
            "action": "install",
            "payload": {
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "westus3",
                "resource_group": "rg-fdai(prod)"
            }
        }).to_string()),
    )
    .await;
    assert_eq!(cfg_status, StatusCode::OK);

    let (pf_status, pf_bytes) = send("GET", "/setup/api/preflight", vec![], None).await;
    assert_eq!(pf_status, StatusCode::OK);
    let pf: Value = serde_json::from_slice(&pf_bytes).unwrap();
    let checks = pf["checks"].as_array().expect("checks");
    let rg_check = checks.iter().find(|c| c["id"] == "target-resource-group").expect("rg preflight check");
    assert_eq!(rg_check["status"], "pass");
    assert!(rg_check["detail"].as_str().unwrap_or("").contains("rg-fdai(prod)"));

    let (rb_status, rb_bytes) = send("GET", "/setup/api/rollback-plan", vec![], None).await;
    assert_eq!(rb_status, StatusCode::OK);
    let rb: Value = serde_json::from_slice(&rb_bytes).unwrap();
    assert_eq!(rb["resource_group"], "rg-fdai(prod)");
    let steps = rb["steps"].as_array().expect("steps");
    assert!(steps[0]["command"].as_str().unwrap_or("").contains("rg-fdai(prod)"));
    assert!(steps[2]["command"].as_str().unwrap_or("").contains("rg-fdai(prod)"));

    srv.abort();
}

#[tokio::test]
async fn exec_target_and_api_validate_subscription_and_forward_release_hub() {
    use crate::hub_bootstrap::validate_azure_subscription_id;
    use crate::hub_bootstrap_exec::{prepare_exec_spec_with_target, BootstrapExecTarget};

    assert!(validate_azure_subscription_id("00000000-1111-2222-3333-444444444444").is_ok());
    assert!(validate_azure_subscription_id("-leading-dash").is_err());
    assert!(validate_azure_subscription_id("sub;rm -rf /").is_err());
    assert!(validate_azure_subscription_id("sub..dot").is_err());

    let spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        deployment_mode: Some("production"),
        region: "westus3",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some("rg-fdai(prod)"), resource_tags: None,
        vnet_name: Some("vnet-fdai-custom"),
        vnet_cidr: Some("172.29.0.0/24"),
        network_access_mode: None,
        private_dns_mode: None,
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: None,
        planned_resources: None,
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: Some("0.5.4"),
        release_channel: Some("RELEASE"),
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    })
    .expect("exec spec should build");

    assert!(spec.argv.windows(2).any(|w| w == ["--vnet-name", "vnet-fdai-custom"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--vnet-cidr", "172.29.0.0/24"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--subscription", "00000000-1111-2222-3333-444444444444"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--resource-group", "rg-fdai(prod)"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--release-hub-url", "https://hub.msfdai.com"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--release-version", "0.5.4"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--channel", "RELEASE"]));

    let out = std::process::Command::new(&spec.script_path)
        .args(&spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
        .output()
        .expect("deploy-console-azure.sh dry-run with full target flags");
    assert!(
        out.status.success(),
        "dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("subscription     : 00000000-1111-2222-3333-444444444444"));
    assert!(stdout.contains("resource_group   : rg-fdai(prod)"));
    assert!(stdout.contains("vnet             : vnet-fdai-custom (172.29.0.0/24; aca=172.29.0.0/26, pe=172.29.0.64/26)"));
    assert!(stdout.contains("release_hub_url  : https://hub.msfdai.com"));

    // Verify POST /setup/api/actions rejects malformed subscription_id with 422.
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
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
            (status, bytes)
        }
    };

    let (_, st_bytes) = send("GET", "/setup/api/status", vec![], None).await;
    let st: Value = serde_json::from_slice(&st_bytes).unwrap();
    let csrf = st["csrf_token"].as_str().unwrap().to_string();

    let (bad_status, bad_bytes) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", format!("http://127.0.0.1:{port}")), ("x-fdai-csrf", csrf)],
        Some(json!({
            "action": "install",
            "payload": {
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "westus3",
                "subscription_id": "--evil-flag"
            }
        }).to_string()),
    )
    .await;
    assert_eq!(bad_status, StatusCode::UNPROCESSABLE_ENTITY);
    let bad_body: Value = serde_json::from_slice(&bad_bytes).unwrap();
    assert_eq!(bad_body["error"], "invalid_subscription_id");

    srv.abort();
}

#[test]
fn vnet_inputs_are_validated() {
    assert_eq!(validate_vnet_cidr("").unwrap(), "");
    assert_eq!(validate_vnet_cidr("10.42.0.0/24").unwrap(), "10.42.0.0/24");
    assert!(validate_vnet_cidr("10.42.0.1/24").is_err());
    assert!(validate_vnet_cidr("8.8.8.0/24").is_err());
    assert!(validate_vnet_cidr("10.0.0.0/26").is_err());
    assert!(validate_vnet_cidr("10.0.0.0/8").is_err());
    assert_eq!(["172.30.0.0/16", "172.31.9.0/24"].map(|c| validate_vnet_cidr(c).unwrap_err()), ["reserved_vnet_cidr"; 2]);
    assert!(validate_vnet_cidr("10.0.0.0/24; id").is_err());
    assert_eq!(validate_vnet_name("vnet-fdai.1").unwrap(), "vnet-fdai.1");
    assert!(validate_vnet_name("-bad").is_err());
    assert!(validate_vnet_name("a b").is_err());
}

#[test]
fn plan_details_include_vnet_and_cli_flags() {
    let sel = validate_bootstrap_matrix("aks", "postgres-aks", "production", "koreacentral").unwrap();
    let custom = build_bootstrap_plan_details_with_network(
        &sel,
        "rg-fdai-aks-krc",
        "auto",
        None,
        "https://hub.msfdai.com",
        Some("vnet-custom-aks"),
        Some("172.29.0.0/24"),
    );
    assert!(custom.iter().any(|l| l.contains("vnet-custom-aks") && l.contains("172.29.0.0/24")));
    assert!(custom
        .iter()
        .any(|l| l.contains("--vnet-name vnet-custom-aks") && l.contains("--vnet-cidr 172.29.0.0/24")));

    let auto = build_bootstrap_plan_details_with_network(
        &sel,
        "rg-fdai-aks-krc",
        "auto",
        None,
        "https://hub.msfdai.com",
        None,
        None,
    );
    assert!(auto.iter().any(|l| l.contains("auto-select free /24")));
    assert!(!auto.iter().any(|l| l.contains("--vnet-name") || l.contains("--vnet-cidr")));
}

#[tokio::test]
async fn setup_api_flows_vnet_name_and_cidr_through_review_preflight_and_rejects_invalid() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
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
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        }
    };

    let (sc, st_body) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(sc, StatusCode::OK);
    let csrf = st_body["csrf_token"].as_str().unwrap().to_string();
    let origin = format!("http://127.0.0.1:{port}");

    // Invalid CIDR fails closed with 422.
    let (bad_code, bad_body) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "aks",
                    "database_placement": "postgres-aks",
                    "region": "koreacentral",
                    "vnet_cidr": "8.8.8.0/24"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(bad_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_body["error"], "invalid_vnet_cidr");

    // Valid custom VNet + /24 CIDR propagates to guided_profile, review.target, review.details, and preflight.
    let (ok_code, ok_body) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin), ("x-fdai-csrf", csrf)],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "aks",
                    "database_placement": "postgres-aks",
                    "region": "koreacentral",
                    "vnet_name": "vnet-fdai-aks-custom",
                    "vnet_cidr": "172.28.0.0/24"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(ok_code, StatusCode::OK);
    assert_eq!(ok_body["guided_profile"]["vnet_name"], "vnet-fdai-aks-custom");
    assert_eq!(ok_body["guided_profile"]["vnet_cidr"], "172.28.0.0/24");
    assert_eq!(ok_body["review"]["target"]["vnet_name"], "vnet-fdai-aks-custom");
    assert_eq!(ok_body["review"]["target"]["vnet_cidr"], "172.28.0.0/24");
    let details: Vec<&str> = ok_body["review"]["details"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(details
        .iter()
        .any(|l| l.contains("--vnet-name vnet-fdai-aks-custom") && l.contains("--vnet-cidr 172.28.0.0/24")));

    let (pf_code, pf_body) = send("GET", "/setup/api/preflight", vec![], None).await;
    assert_eq!(pf_code, StatusCode::OK);
    assert_eq!(pf_body["ready_for_plan"], true);
    assert!(pf_body["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "target-vnet"
            && c["status"] == "pass"
            && c["detail"].as_str().unwrap_or("").contains("172.28.0.0/24")));

    srv.abort();
}

#[tokio::test]
async fn custom_naming_convention_builds_manifest_rejects_invalid_and_executes_dry_run() {
    let sel = validate_bootstrap_matrix("container-apps", "postgres-aca", "production", "koreacentral").unwrap();
    let naming = parse_and_validate_naming_convention(&json!({
        "mode": "custom",
        "org_code": "acme",
        "system_code": "fdai",
        "postfix": "01",
        "overrides": {
            "subnet_aca": "acme-fdai-snet-app-pri",
            "subnet_pe": "acme-fdai-snet-db-pri"
        }
    }))
    .expect("valid custom naming");

    let planned = resolve_planned_resources(&sel, None, None, None, Some("172.29.0.0/24"), &naming);
    let by_key = |k: &str| planned.iter().find(|r| r.key == k).map(|r| r.name.as_str()).unwrap_or("");
    assert_eq!(by_key("vnet"), "acme-fdai-vnet-01");
    assert_eq!(by_key("subnet_aca"), "acme-fdai-snet-app-pri");
    assert_eq!(by_key("subnet_pe"), "acme-fdai-snet-db-pri");
    assert_eq!(by_key("acr"), "acmefdaicr01");
    assert_eq!(by_key("storage_account"), "acmefdaist01");
    assert_eq!(by_key("resource_group"), "acme-fdai-rg-01");
    assert!(planned.iter().all(|r| r.valid));

    // Hyphenated ACR override must fail ARM validation.
    assert!(parse_and_validate_naming_convention(&json!({
        "mode": "custom",
        "overrides": { "acr": "bad-hyphen-acr" }
    }))
    .is_err());

    // Build exec spec and run deploy-console-azure.sh --dry-run end-to-end with custom names.
    let spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some(by_key("resource_group")), resource_tags: None,
        vnet_name: Some(by_key("vnet")),
        vnet_cidr: Some("172.29.0.0/24"),
        network_access_mode: None,
        private_dns_mode: None,
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: Some(&naming),
        planned_resources: Some(&planned),
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: None,
        release_channel: None,
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    })
    .expect("custom naming exec spec should build");

    assert!(spec.argv.iter().any(|a| a == "--allow-custom-naming"));
    assert!(spec.argv.windows(2).any(|w| w == ["--acr-name", "acmefdaicr01"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--subnet-aca-name", "acme-fdai-snet-app-pri"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--subnet-pe-name", "acme-fdai-snet-db-pri"]));

    let out = std::process::Command::new(&spec.script_path)
        .args(&spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
        .output()
        .expect("deploy-console-azure.sh dry-run with custom naming");
    assert!(
        out.status.success(),
        "custom naming dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Pre-Creation Azure Resource Name Manifest:"));
    assert!(stdout.contains("acme-fdai-rg-01"));
    assert!(stdout.contains("acmefdaicr01"));
    assert!(stdout.contains("acme-fdai-snet-app-pri"));
    assert!(stdout.contains("acme-fdai-snet-db-pri"));

    // Duplicate sibling names (e.g. ca_console == ca_operator) must be flagged invalid.
    let dup_naming = parse_and_validate_naming_convention(&json!({
        "mode": "custom",
        "org_code": "acme",
        "system_code": "fdai",
        "overrides": {
            "ca_console": "acme-fdai-dup",
            "ca_operator": "acme-fdai-dup"
        }
    }))
    .unwrap();
    let dup_planned = resolve_planned_resources(&sel, None, None, None, None, &dup_naming);
    assert!(dup_planned
        .iter()
        .any(|r| r.key == "ca_operator" && !r.valid && r.error.as_deref() == Some("duplicate_resource_name")));

    // Equivalent CLI suffix carries --allow-custom-naming and --naming-* flags.
    let cli_suffix = format_equivalent_cli_naming_suffix(&naming, &planned);
    assert!(cli_suffix.contains("--allow-custom-naming"));
    assert!(cli_suffix.contains("--naming-org acme"));
    assert!(cli_suffix.contains("--naming-postfix 01"));
    // No flag carries the environment code, so the command must name each resource as the plan does.
    let web = planned.iter().find(|r| r.key == "ca_console").unwrap();
    assert!(cli_suffix.contains(&format!("--ca-console-name {}", web.name)), "{cli_suffix}");
}

#[tokio::test]
async fn enterprise_naming_covers_all_aca_aks_resources_custom_templates_and_preview_api() {
    use crate::hub_bootstrap_naming::{render_naming_template, TemplateContext};

    // 1. Custom template rendering covers diverse enterprise patterns (CDN, VM, short system, alnum, subnet).
    let ctx_cdn = TemplateContext {
        prefix: "",
        org: "acme",
        system: "fdai",
        system_short: "f",
        env: "prd",
        region: "krc",
        type_code: "cdn",
        role: "",
        workload: "",
        mgmt: "",
        zone: "",
        index: "",
        uniq: "",
        postfix: "",
    };
    assert_eq!(
        render_naming_template("{org}-{system}-{env}-{type}", &ctx_cdn, false, "-"),
        "acme-fdai-prd-cdn"
    );
    assert!(validate_arm_name_for_key("frontdoor_profile", "acme-fdai-prd-cdn").is_ok());
    assert!(validate_arm_name_for_key("key_vault", "acme-fdai-kv").is_ok());
    for bad in ["kv", "1acme-kv", "acme--kv", "acme-kv-", "acme_kv", "acme-fdai-kv-longer-than-24"] {
        assert!(validate_arm_name_for_key("key_vault", bad).is_err(), "{bad}");
    }
    assert!(validate_arm_name_for_key("eventhub_namespace", "acme-fdai-eh").is_ok());

    let ctx_vm = TemplateContext {
        role: "app",
        index: "1",
        ..ctx_cdn
    };
    assert_eq!(
        render_naming_template("{org}-{system_short}-{role}{index}", &ctx_vm, false, "-"),
        "acme-f-app1"
    );
    assert!(validate_arm_name_for_key("vm", "acme-f-app1").is_ok());

    // 2. ACA + self-hosted covers all 20 generated resources (including LAW, CAJ, Share, PSC, DNS Link, Entra App).
    let naming_aca = parse_and_validate_naming_convention(&json!({
        "mode": "custom",
        "org_code": "acme",
        "system_code": "fdai",
        "templates": {
            "container_app": "{org}-{system}-{type}-{role}",
            "subnet": "{org}-{system}-{type}-{role}-{zone}",
            "alphanumeric": "{org}{system}{type}"
        }
    }))
    .expect("custom template naming should parse");
    let sel_aca = validate_bootstrap_matrix("container-apps", "postgres-aca", "production", "koreacentral").unwrap();
    let planned_aca = resolve_planned_resources(&sel_aca, None, None, None, None, &naming_aca);
    let aca_map: std::collections::BTreeMap<&str, &str> = planned_aca
        .iter()
        .map(|r| (r.key.as_str(), r.name.as_str()))
        .collect();
    assert!(planned_aca.iter().all(|r| r.valid), "all ACA planned resources must be valid: {planned_aca:#?}");
    assert_eq!(aca_map.get("resource_group"), Some(&"acme-fdai-rg"));
    assert_eq!(aca_map.get("vnet"), Some(&"acme-fdai-vnet"));
    assert_eq!(aca_map.get("subnet_aca"), Some(&"acme-fdai-snet-app-pri"));
    assert_eq!(aca_map.get("subnet_pe"), Some(&"acme-fdai-snet-pe-pri"));
    assert_eq!(aca_map.get("log_analytics"), Some(&"acme-fdai-log"));
    assert_eq!(aca_map.get("aca_env"), Some(&"acme-fdai-cae"));
    assert_eq!(aca_map.get("ca_console"), Some(&"acme-fdai-ca-web"));
    assert_eq!(aca_map.get("ca_operator"), Some(&"acme-fdai-ca-ops"));
    assert_eq!(aca_map.get("ca_core"), Some(&"acme-fdai-ca-core"));
    assert_eq!(aca_map.get("ca_postgres"), Some(&"acme-fdai-ca-pg"));
    assert_eq!(aca_map.get("caj_pg_migrate"), Some(&"acme-fdai-caj-mig"));
    assert_eq!(aca_map.get("acr"), Some(&"acmefdaicr"));
    assert_eq!(aca_map.get("storage_account"), Some(&"acmefdaist"));
    assert_eq!(aca_map.get("storage_share"), Some(&"acme-fdai-share-pgdata"));
    assert_eq!(aca_map.get("pe_file"), Some(&"acme-fdai-pep-file"));
    assert_eq!(aca_map.get("pe_file_psc"), Some(&"acme-fdai-psc-file"));
    assert_eq!(aca_map.get("private_dns_link"), Some(&"acme-fdai-link-file"));
    assert_eq!(aca_map.get("uami_console"), Some(&"acme-fdai-id-console"));
    assert_eq!(aca_map.get("uami_operator"), Some(&"acme-fdai-id-operator"));
    assert_eq!(aca_map.get("uami_core"), Some(&"acme-fdai-id-core"));
    assert_eq!(aca_map.get("entra_app"), Some(&"acme-fdai-app-console"));
    assert_eq!(aca_map.get("key_vault"), Some(&"acme-fdai-kv"));
    assert!(!aca_map.contains_key("pe_key_vault"), "public mode has no private endpoint");

    // 3. AKS + managed PG covers AKS cluster, AKS node RG, AKS node pool, subnet_aks, postgres, entra_app & dry-run!
    let sel_aks = validate_bootstrap_matrix("aks", "postgres-flex", "production", "koreacentral").unwrap();
    let planned_aks = resolve_planned_resources(&sel_aks, None, None, None, None, &naming_aca);
    let aks_map: std::collections::BTreeMap<&str, &str> = planned_aks
        .iter()
        .map(|r| (r.key.as_str(), r.name.as_str()))
        .collect();
    assert!(planned_aks.iter().all(|r| r.valid), "all AKS planned resources must be valid: {planned_aks:#?}");
    assert_eq!(aks_map.get("aks_cluster"), Some(&"acme-fdai-aks"));
    assert_eq!(aks_map.get("aks_node_rg"), Some(&"acme-fdai-rg-node"));
    assert_eq!(aks_map.get("aks_nodepool"), Some(&"npfdai"));
    assert_eq!(aks_map.get("subnet_aks"), Some(&"acme-fdai-snet-aks-pri"));
    assert_eq!(aks_map.get("postgres"), Some(&"acme-fdai-psql"));
    assert_eq!(aks_map.get("entra_app"), Some(&"acme-fdai-app-console"));

    let aks_spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "aks",
        database_placement: "postgres-flex",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some(aks_map["resource_group"]), resource_tags: None,
        vnet_name: Some(aks_map["vnet"]),
        vnet_cidr: Some("172.29.0.0/24"),
        network_access_mode: None,
        private_dns_mode: None,
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: Some(&naming_aca),
        planned_resources: Some(&planned_aks),
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: Some("0.5.4"),
        release_channel: Some("RELEASE"),
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    })
    .expect("AKS custom naming exec spec should build");
    assert!(aks_spec.argv.windows(2).any(|w| w == ["--aks-node-rg", "acme-fdai-rg-node"]));
    assert!(aks_spec.argv.windows(2).any(|w| w == ["--aks-nodepool-name", "npfdai"]));
    assert!(aks_spec.argv.windows(2).any(|w| w == ["--entra-app-name", "acme-fdai-app-console"]));

    let aks_out = std::process::Command::new(&aks_spec.script_path)
        .args(&aks_spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
        .output()
        .expect("deploy-console-azure.sh AKS dry-run with custom naming");
    assert!(
        aks_out.status.success(),
        "AKS custom naming dry-run failed: {}",
        String::from_utf8_lossy(&aks_out.stderr)
    );
    let aks_stdout = String::from_utf8_lossy(&aks_out.stdout);
    assert!(aks_stdout.contains("acme-fdai-aks"));
    assert!(aks_stdout.contains("acme-fdai-rg-node"));
    assert!(aks_stdout.contains("npfdai"));
    assert!(aks_stdout.contains("acme-fdai-psql"));

    // 4. Duplicate AKS node RG == resource_group must be rejected.
    let dup_rg_naming = parse_and_validate_naming_convention(&json!({
        "mode": "custom",
        "org_code": "acme",
        "overrides": {
            "resource_group": "acme-fdai-rg",
            "aks_node_rg": "acme-fdai-rg"
        }
    }))
    .unwrap();
    let dup_rg_rows = resolve_planned_resources(&sel_aks, None, None, None, None, &dup_rg_naming);
    assert!(dup_rg_rows
        .iter()
        .any(|r| r.key == "aks_node_rg" && !r.valid && r.error.as_deref() == Some("duplicate_resource_name")));

    // 5. POST /setup/api/naming/preview returns all resources + fixed Private DNS zone.
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let st_req = HyperRequest::builder()
        .method("GET")
        .uri(format!("http://127.0.0.1:{port}/setup/api/status"))
        .body(Full::new(Bytes::new()))
        .unwrap();
    let st_resp = client.request(st_req).await.unwrap();
    let st_body = st_resp.into_body().collect().await.unwrap().to_bytes();
    let csrf_np = serde_json::from_slice::<Value>(&st_body).unwrap()["csrf_token"]
        .as_str()
        .unwrap()
        .to_string();
    let req = HyperRequest::builder()
        .method("POST")
        .uri(format!("http://127.0.0.1:{port}/setup/api/naming/preview"))
        .header("origin", format!("http://127.0.0.1:{port}"))
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/json")
        .header("x-fdai-csrf", csrf_np)
        .body(Full::new(Bytes::from(
            json!({
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "koreacentral",
                "naming": {
                    "mode": "custom",
                    "org_code": "acme",
                    "system_code": "fdai"
                }
            })
            .to_string(),
        )))
        .unwrap();
    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    srv.abort();
    assert_eq!(body.get("valid").and_then(Value::as_bool), Some(true));
    assert_eq!(body.get("invalid_count").and_then(Value::as_u64), Some(0));
    let preview_rows = body
        .get("planned_resources")
        .and_then(Value::as_array)
        .expect("planned_resources array");
    assert_eq!(preview_rows.len(), 24);
    let fixed_rows = body
        .get("fixed_resources")
        .and_then(Value::as_array)
        .expect("fixed_resources array");
    assert_eq!(fixed_rows.len(), 1);
    assert_eq!(
        fixed_rows[0].get("name").and_then(Value::as_str),
        Some("privatelink.file.core.windows.net")
    );
}

#[test]
fn release_version_validation_and_newest_semver_ordering_work() {
    assert_eq!(validate_release_version("v0.5.4").unwrap(), "0.5.4");
    assert_eq!(validate_release_version("0.5.10-rc.1").unwrap(), "0.5.10-rc.1");
    assert_eq!(validate_release_version("").unwrap(), "");
    assert!(validate_release_version("0.5.4; rm -rf /").is_err());
    assert!(validate_release_version("latest").is_err());

    assert_eq!(validate_release_channel("release").unwrap(), "RELEASE");
    assert_eq!(validate_release_channel("rc").unwrap(), "RELEASE_CANDIDATE");
    assert_eq!(validate_release_channel("DEV").unwrap(), "DEV");
    assert!(validate_release_channel("nightly").is_err());

    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    {
        let mut g = hub.data.write().unwrap();
        g.accepted_catalog = Some(crate::hub_state::AcceptedCatalogState {
            revision: 1,
            sha256: String::from("abc"),
            expires_at: String::from("2027-01-01T00:00:00Z"),
            channels: std::collections::BTreeMap::new(),
            releases: vec![
                crate::hub_state::AcceptedCatalogRelease {
                    release_id: String::from("0.5.0"),
                    digest: String::from("sha256:050"),
                    source_commit: String::new(),
                    platform_tag: String::new(),
                    channels: vec![String::from("RELEASE_CANDIDATE")],
                    schema_target: None,
                    schema_range: None,
                    images: Vec::new(),
                    source_registry: None,
                    recall_notices: Vec::new(),
                    recalled: false,
                },
                crate::hub_state::AcceptedCatalogRelease {
                    release_id: String::from("0.5.1"),
                    digest: String::from("sha256:051"),
                    source_commit: String::new(),
                    platform_tag: String::new(),
                    channels: vec![String::from("RELEASE_CANDIDATE")],
                    schema_target: None,
                    schema_range: None,
                    images: Vec::new(),
                    source_registry: None,
                    recall_notices: Vec::new(),
                    recalled: false,
                },
            ],
        });
    }
    let mut session = new_bootstrap_session(BootstrapDefaults::from_env());
    session.live_catalog_releases = vec![
        json!({ "release_id": "0.5.2", "channels": ["RELEASE_CANDIDATE", "RELEASE"], "platform_tag": "", "digest": "sha256:052", "image_count": 3, "source": "release_hub" }),
        json!({ "release_id": "0.5.4", "channels": ["RELEASE_CANDIDATE", "RELEASE"], "platform_tag": "", "digest": "sha256:054", "image_count": 3, "source": "release_hub" }),
    ];
    let payload = render_status_payload(&session, &hub);
    let ids: Vec<&str> = payload["available_releases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.get("release_id").and_then(Value::as_str))
        .collect();
    assert_eq!(ids, vec!["0.5.4", "0.5.2", "0.5.1", "0.5.0"]);
}

#[tokio::test]
async fn custom_naming_stays_consistent_across_status_review_and_preflight_with_toolchain_meta() {
    let hub = LifecycleHubState::open_ephemeral("https://hub.msfdai.com");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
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
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        }
    };

    let (_, st_json) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();
    let origin = format!("http://127.0.0.1:{port}");

    let (inst_code, inst_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(json!({
            "action": "install",
            "payload": {
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "koreacentral",
                "naming": {
                    "mode": "custom",
                    "org_code": "contoso",
                    "system_code": "fdai",
                    "env_code": "prd"
                }
            }
        }).to_string()),
    )
    .await;
    assert_eq!(inst_code, StatusCode::OK);
    assert_eq!(inst_json["guided_profile"]["resource_group"], "contoso-fdai-rg-prd");
    assert_eq!(inst_json["guided_profile"]["resource_group_mode"], "custom");
    assert_eq!(inst_json["guided_profile"]["resource_group_generated"], true);
    assert_eq!(inst_json["guided_profile"]["vnet_name_mode"], "custom");
    assert_eq!(inst_json["review"]["target"]["resource_group"], "contoso-fdai-rg-prd");
    assert_eq!(inst_json["review"]["target"]["resource_group_mode"], "custom");

    let (pf_code, pf_json) = send("GET", "/setup/api/preflight", vec![], None).await;
    assert_eq!(pf_code, StatusCode::OK);
    assert_eq!(pf_json["ready_for_plan"], true);
    let checks = pf_json["checks"].as_array().unwrap();
    let rg_chk = checks.iter().find(|c| c["id"] == "target-resource-group").unwrap();
    assert!(rg_chk["detail"].as_str().unwrap().contains("contoso-fdai-rg-prd"));
    assert!(rg_chk["detail_ko"].as_str().unwrap().contains("contoso-fdai-rg-prd"));
    assert!(checks.iter().all(|c| c["detail_ko"].as_str().is_some_and(|s| !s.is_empty())));

    let tc_meta = pf_json["toolchain_meta"].as_array().unwrap();
    let find_tool = |name: &str| tc_meta.iter().find(|t| t["tool"] == name).unwrap();
    assert_eq!(find_tool("az")["required"], true);
    assert_eq!(find_tool("kubectl")["required"], false);
    assert_eq!(find_tool("psql")["required"], false);
    assert_eq!(find_tool("docker")["required"], false);

    // Switch to AKS + managed PostgreSQL and verify kubectl & psql become required.
    let (cfg_code, _) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin), ("x-fdai-csrf", csrf)],
        Some(json!({
            "action": "configure",
            "payload": {
                "runtime_platform": "aks",
                "database_placement": "postgres-flex",
                "region": "koreacentral"
            }
        }).to_string()),
    )
    .await;
    assert_eq!(cfg_code, StatusCode::OK);
    let (pf2_code, pf2_json) = send("GET", "/setup/api/preflight", vec![], None).await;
    assert_eq!(pf2_code, StatusCode::OK);
    let tc_meta2 = pf2_json["toolchain_meta"].as_array().unwrap();
    let find_tool2 = |name: &str| tc_meta2.iter().find(|t| t["tool"] == name).unwrap();
    assert_eq!(find_tool2("kubectl")["required"], true);
    assert_eq!(find_tool2("psql")["required"], true);
    assert_eq!(find_tool2("docker")["required"], false);

    srv.abort();
}

#[test]
fn always_on_lifecycle_hub_exec_spec_and_validation_enforces_phase1_and_phase2_contracts() {
    use crate::hub_bootstrap_exec::{prepare_lifecycle_hub_exec_spec, LifecycleHubExecTarget};

    assert_eq!(validate_install_target("").unwrap(), "console");
    assert_eq!(validate_install_target("console").unwrap(), "console");
    assert_eq!(validate_install_target("lifecycle-hub").unwrap(), "lifecycle-hub");
    assert_eq!(validate_install_target("always-on-hub").unwrap(), "lifecycle-hub");
    assert_eq!(validate_install_target("invalid-target").unwrap_err(), "invalid_install_target");

    let phase1 = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: "koreacentral", database_placement: "postgres-aca", deployment_mode: Some("production"),
        subscription_id: Some("00000000-0000-0000-0000-000000000001"), resource_group: Some("rg-fdai-hub-krc-test"),
        resource_tags: None, vnet_name: None, vnet_cidr: None, network_access_mode: None, private_dns_mode: None,
        private_dns_resource_group: None, allowed_cidrs: None, egress: None, naming: None, planned_resources: None,
        hub_app_name: Some("ca-fdai-hub-krc-test"), hub_image: None, release_hub_url: Some("https://hub.msfdai.com"),
        entra_tenant_id: None, entra_client_id: None, entra_operator_scope: None, entra_operator_ids: None,
        bind_entra_only: false, live_apply_requested: false,
    })
    .expect("phase 1 lifecycle-hub spec must build");
    assert!(phase1.dry_run);
    assert!(phase1.script_path.ends_with("deploy-lifecycle-hub-azure.sh"));
    assert!(phase1.argv.contains(&String::from("--region")));
    assert!(phase1.argv.contains(&String::from("koreacentral")));
    assert!(phase1.argv.contains(&String::from("embedded-files")));
    assert!(phase1.argv.windows(2).any(|w| w == ["--mode", "production"]));
    assert!(phase1.argv.windows(2).any(|w| w == ["--tag", "fdai:managed=true"]));
    assert!(phase1.argv.windows(2).any(|w| w == ["--tag", "fdai:layer=ops-bootstrap"]));
    assert!(phase1.argv.contains(&String::from("--dry-run")));

    let unpaired = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: "koreacentral", database_placement: "postgres-flex", deployment_mode: Some("production"),
        subscription_id: None, resource_group: None, resource_tags: None, vnet_name: None, vnet_cidr: None,
        network_access_mode: None, private_dns_mode: None, private_dns_resource_group: None, allowed_cidrs: None, egress: None,
        naming: None, planned_resources: None, hub_app_name: None, hub_image: None, release_hub_url: None,
        entra_tenant_id: Some("11111111-1111-1111-1111-111111111111"), entra_client_id: None,
        entra_operator_scope: None, entra_operator_ids: None, bind_entra_only: false, live_apply_requested: false,
    });
    assert_eq!(unpaired.unwrap_err(), "entra_tenant_and_client_must_be_paired");

    let missing_phase2 = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: "koreacentral", database_placement: "postgres-aca", deployment_mode: Some("production"),
        subscription_id: None, resource_group: Some("rg-fdai-hub-krc-test"), resource_tags: None,
        vnet_name: None, vnet_cidr: None, network_access_mode: None, private_dns_mode: None,
        private_dns_resource_group: None, allowed_cidrs: None, egress: None, naming: None, planned_resources: None,
        hub_app_name: Some("ca-fdai-hub-krc-test"), hub_image: None, release_hub_url: None,
        entra_tenant_id: None, entra_client_id: None, entra_operator_scope: None, entra_operator_ids: None,
        bind_entra_only: true, live_apply_requested: false,
    });
    assert_eq!(missing_phase2.unwrap_err(), "entra_tenant_and_client_required");

    let phase2 = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
        region: "koreacentral", database_placement: "postgres-aca", deployment_mode: Some("production"),
        subscription_id: None, resource_group: Some("rg-fdai-hub-krc-test"), resource_tags: None,
        vnet_name: None, vnet_cidr: None, network_access_mode: None, private_dns_mode: None,
        private_dns_resource_group: None, allowed_cidrs: None, egress: None, naming: None, planned_resources: None,
        hub_app_name: Some("ca-fdai-hub-krc-test"), hub_image: None, release_hub_url: None,
        entra_tenant_id: Some("11111111-1111-1111-1111-111111111111"),
        entra_client_id: Some("22222222-2222-2222-2222-222222222222"),
        entra_operator_scope: Some("api://22222222-2222-2222-2222-222222222222/Hub.Operator"),
        entra_operator_ids: Some("33333333-3333-3333-3333-333333333333"),
        bind_entra_only: true, live_apply_requested: false,
    })
    .expect("phase 2 bind-entra-only spec must build");
    assert!(phase2.argv.contains(&String::from("--bind-entra-only")));
    assert!(phase2.argv.contains(&String::from("--entra-tenant-id")));
    assert!(phase2.argv.contains(&String::from("--entra-client-id")));
    assert!(phase2.argv.contains(&String::from("--entra-operator-ids")));
    assert!(phase2.argv.contains(&String::from("--dry-run")));
}

#[tokio::test]
async fn setup_api_supports_always_on_lifecycle_hub_plan_and_phase2_entra_handoff() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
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

    let (st_code, st_json) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(st_code, StatusCode::OK);
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();
    assert!(st_json["supported_matrix"]["install_targets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "lifecycle-hub"));

    // 1. Submit Always-on Lifecycle Hub install plan (no Entra fields -> Phase 1 standby).
    let (plan_code, plan_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "install_target": "lifecycle-hub",
                    "database_placement": "postgres-aca",
                    "region": "koreacentral",
                    "resource_group": "rg-fdai-hub-krc-demo",
                    "hub_app_name": "ca-fdai-hub-krc-demo"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(plan_code, StatusCode::OK);
    assert_eq!(plan_json["phase"], "review");
    assert_eq!(plan_json["guided_profile"]["install_target"], "lifecycle-hub");
    assert!(plan_json["review"]["title"]
        .as_str()
        .unwrap()
        .contains("Always-on Lifecycle Hub"));
    assert_eq!(
        plan_json["review"]["confirmation_required"],
        "DEPLOY lifecycle-hub postgres-aca"
    );
    assert_eq!(plan_json["hub_entra_handoff"]["entra_bound"], false);
    assert!(plan_json["hub_entra_handoff"]["entra_admin_cli_snippet"]
        .as_str()
        .unwrap()
        .contains("az ad app create"));

    // 2. Approve plan in safe dry-run mode and wait for deploy-lifecycle-hub-azure.sh --dry-run.
    let (dec_code, dec_json) = send(
        "POST",
        "/setup/api/decisions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "approved": true,
                "request_id": plan_json["request_id"],
                "review_id": plan_json["review"]["id"],
                "digest": plan_json["review"]["digest"],
                "confirmation": "DEPLOY lifecycle-hub postgres-aca",
                "execute_live": false
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(dec_code, StatusCode::OK);
    assert_eq!(dec_json["execution"]["dry_run"], true);

    let mut finished = dec_json;
    for _ in 0..150 {
        if finished["execution"]["status"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, next_st) = send("GET", "/setup/api/status", vec![], None).await;
        finished = next_st;
    }
    assert_eq!(finished["execution"]["status"], "succeeded", "dry-run failed: {finished:#?}");
    assert_eq!(finished["execution"]["exit_code"], 0);
    assert!(finished["execution"]["log_tail"]
        .as_str()
        .unwrap()
        .contains("DRY-RUN VERIFIED"));

    // 3. Reject invalid UUID on bind_hub_entra, then run Phase 2 dry-run cleanly.
    let (bad_code, bad_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "bind_hub_entra",
                "payload": {
                    "entra_tenant_id": "not-a-uuid",
                    "entra_client_id": "22222222-2222-2222-2222-222222222222"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(bad_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_json["error"], "invalid_entra_tenant_id");

    let (bind_code, bind_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "bind_hub_entra",
                "payload": {
                    "resource_group": "rg-fdai-hub-krc-demo",
                    "hub_app_name": "ca-fdai-hub-krc-demo",
                    "entra_tenant_id": "11111111-1111-1111-1111-111111111111",
                    "entra_client_id": "22222222-2222-2222-2222-222222222222",
                    "entra_operator_ids": "33333333-3333-3333-3333-333333333333",
                    "execute_live": false
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(bind_code, StatusCode::OK);
    let mut bind_done = bind_json;
    for _ in 0..150 {
        if bind_done["execution"]["status"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, next_st) = send("GET", "/setup/api/status", vec![], None).await;
        bind_done = next_st;
    }
    assert_eq!(bind_done["execution"]["status"], "succeeded", "phase 2 dry-run failed: {bind_done:#?}");
    assert_eq!(bind_done["execution"]["exit_code"], 0);
    assert_eq!(bind_done["hub_entra_handoff"]["entra_tenant_id"], "11111111-1111-1111-1111-111111111111");
    assert_eq!(bind_done["hub_entra_handoff"]["entra_client_id"], "22222222-2222-2222-2222-222222222222");

    srv.abort();
}

#[test]
fn private_endpoint_validators_and_planned_resources_work_fail_closed() {
    use crate::hub_bootstrap_exec::{prepare_exec_spec_with_target, BootstrapExecTarget};

    assert_eq!(validate_network_access_mode("").unwrap(), "public");
    assert_eq!(validate_network_access_mode("private-backends").unwrap(), "private-backends");
    assert_eq!(validate_network_access_mode("full-private").unwrap(), "full-private");
    assert_eq!(validate_network_access_mode("invalid-mode"), Err("invalid_network_access_mode"));

    assert_eq!(validate_private_dns_mode("").unwrap(), "auto");
    assert_eq!(validate_private_dns_mode("existing").unwrap(), "existing");
    assert_eq!(validate_private_dns_mode("manual"), Err("invalid_private_dns_mode"));

    assert_eq!(
        validate_optional_cidr_list("203.0.113.0/24, 198.51.100.10/32").unwrap(),
        "203.0.113.0/24,198.51.100.10/32"
    );
    assert!(validate_optional_cidr_list("203.0.113.1/24").is_err());
    assert!(validate_optional_cidr_list("not-a-cidr").is_err());

    // AKS private mode rejects /25 because it cannot split /25 AKS + /26 PE subnets.
    assert!(validate_vnet_cidr_for_network_mode(Some("10.42.0.0/25"), "aks", "private-backends").is_err());
    assert!(validate_vnet_cidr_for_network_mode(Some("10.42.0.0/24"), "aks", "private-backends").is_ok());
    assert!(validate_vnet_cidr_for_network_mode(Some("10.42.0.0/25"), "container-apps", "full-private").is_ok());

    let sel_aca_managed = BootstrapMatrixSelection {
        runtime_platform: String::from("container-apps"),
        database_placement: String::from("postgres-flex"),
        deployment_mode: String::from("production"),
        region: String::from("koreacentral"),
    };
    let naming = NamingConvention::default();
    let planned_priv = resolve_planned_resources_with_network(
        &sel_aca_managed,
        Some("00000000-1111-2222-3333-444444444444"),
        None,
        None,
        None,
        "private-backends",
        &naming,
    );
    assert!(planned_priv.iter().all(|r| r.valid), "all private planned resources must be valid: {planned_priv:#?}");
    let keys: std::collections::BTreeSet<&str> = planned_priv.iter().map(|r| r.key.as_str()).collect();
    for expected in [
        "vnet",
        "subnet_aca",
        "subnet_pe",
        "pe_acr",
        "pe_acr_psc",
        "dns_link_acr",
        "key_vault",
        "pe_key_vault",
        "pe_key_vault_psc",
        "dns_link_key_vault",
        "ai_account",
        "pe_ai",
        "caj_pg_migrate",
        "pe_postgres",
        "pe_postgres_psc",
        "dns_link_postgres",
    ] {
        assert!(keys.contains(expected), "missing planned key '{expected}' in {keys:?}");
    }

    let fixed_full = fixed_azure_resources_with_network(&sel_aca_managed, "full-private");
    let fixed_names: Vec<&str> = fixed_full
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.get("name").and_then(Value::as_str))
        .collect();
    assert!(fixed_names.contains(&"privatelink.azurecr.io"));
    assert!(fixed_names.contains(&"privatelink.vaultcore.azure.net"));
    assert!(fixed_names.contains(&"privatelink.openai.azure.com"));
    assert!(fixed_names.contains(&"privatelink.postgres.database.azure.com"));
    assert!(fixed_names.contains(&"privatelink.koreacentral.azurecontainerapps.io"));

    // Existing DNS mode without RG must fail closed.
    let missing_dns_rg = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-flex",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some("rg-fdai-priv"), resource_tags: None,
        vnet_name: None,
        vnet_cidr: Some("10.42.0.0/24"),
        network_access_mode: Some("private-backends"),
        private_dns_mode: Some("existing"),
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: None,
        planned_resources: None,
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: None,
        release_channel: None,
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    });
    assert_eq!(missing_dns_rg.err(), Some("private_dns_resource_group_required"));

    // Valid private-backends exec spec passes exact flags and succeeds under --dry-run.
    let spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-flex",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some("rg-fdai-priv"), resource_tags: None,
        vnet_name: Some("vnet-fdai-priv"),
        vnet_cidr: Some("10.42.0.0/24"),
        network_access_mode: Some("private-backends"),
        private_dns_mode: Some("existing"),
        private_dns_resource_group: Some("rg-hub-dns"),
        console_allowed_cidrs: Some("203.0.113.0/24"), egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: None,
        console_owner_id: None,
        naming: None,
        planned_resources: None,
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: None,
        release_channel: None,
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    })
    .expect("private-backends spec should build");

    assert!(spec.argv.windows(2).any(|w| w == ["--network-mode", "private-backends"]));
    assert!(spec.argv.iter().any(|a| a == "--no-allow-azure-services"));
    assert!(spec.argv.windows(2).any(|w| w == ["--private-dns-mode", "existing"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--private-dns-rg", "rg-hub-dns"]));
    assert!(spec.argv.windows(2).any(|w| w == ["--console-allowed-cidrs", "203.0.113.0/24"]));

    let out = std::process::Command::new(&spec.script_path)
        .args(&spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
        .output()
        .expect("deploy-console-azure.sh private-backends dry-run");
    assert!(
        out.status.success(),
        "private-backends dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("network_mode     : private-backends"));
    assert!(stdout.contains("acr_sku=Premium"));
    assert!(stdout.contains("pe_acr"));
    assert!(stdout.contains("pe_postgres"));
    assert!(stdout.contains("caj_pg_migrate"));
}

#[tokio::test]
async fn setup_api_flows_private_endpoint_mode_through_plan_digest_and_dry_run() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_lifecycle_hub_router_with_state(hub);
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

    let (st_code, st_json) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(st_code, StatusCode::OK);
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();
    assert_eq!(st_json["guided_profile"]["network_access_mode"], "private-backends");

    // 1. Naming preview with private-backends includes ACR + PG PEs and subnet_pe.
    let (prev_code, preview) = send(
        "POST",
        "/setup/api/naming/preview",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "runtime_platform": "aks",
                "database_placement": "postgres-flex",
                "region": "koreacentral",
                "network_access_mode": "private-backends"
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(prev_code, StatusCode::OK);
    assert_eq!(preview["valid"], true);
    assert_eq!(preview["network_access_mode"], "private-backends");
    let preview_keys: Vec<&str> = preview["planned_resources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.get("key").and_then(Value::as_str))
        .collect();
    assert!(preview_keys.contains(&"subnet_pe"));
    assert!(preview_keys.contains(&"pe_acr"));
    assert!(preview_keys.contains(&"pe_postgres"));

    // 2. Reject invalid private_dns_mode=existing without RG.
    let (bad_code, bad_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-flex",
                    "region": "koreacentral",
                    "network_access_mode": "private-backends",
                    "private_dns_mode": "existing"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(bad_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_json["error"], "private_dns_resource_group_required");

    // 3. Create valid full-private plan and approve dry-run execution.
    let (plan_code, plan_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-flex",
                    "region": "koreacentral",
                    "vnet_cidr": "10.42.0.0/24",
                    "network_access_mode": "full-private", "egress_mode": "nat",
                    "private_dns_mode": "auto"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(plan_code, StatusCode::OK);
    assert_eq!(plan_json["review"]["target"]["network_access_mode"], "full-private");
    let details = plan_json["review"]["details"].as_array().unwrap();
    assert!(details
        .iter()
        .any(|d| d.as_str().unwrap_or("").contains("--network-mode full-private")));

    let (dec_code, dec_json) = send(
        "POST",
        "/setup/api/decisions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "request_id": plan_json["request_id"],
                "review_id": plan_json["review"]["id"],
                "digest": plan_json["review"]["digest"],
                "confirmation": plan_json["review"]["confirmation_required"],
                "approved": true,
                "execute_live": false
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(dec_code, StatusCode::OK);
    let mut finished = dec_json;
    for _ in 0..150 {
        if finished["execution"]["status"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, next_st) = send("GET", "/setup/api/status", vec![], None).await;
        finished = next_st;
    }
    assert_eq!(finished["execution"]["status"], "succeeded", "full-private dry-run failed: {finished:#?}");
    assert_eq!(finished["execution"]["exit_code"], 0);
    assert!(finished["execution"]["command_preview"]
        .as_str()
        .unwrap()
        .contains(" --egress-mode nat"));
    assert!(finished["execution"]["log_tail"]
        .as_str()
        .unwrap()
        .contains("internal-only:5290"));

    srv.abort();
}

#[tokio::test]
async fn split_privilege_console_entra_app_id_and_handoff_classification_and_verify() {
    use crate::hub_bootstrap_exec::{
        classify_bootstrap_failure, prepare_exec_spec_with_target, BootstrapExecTarget,
    };

    // 1. Handoff failure classifications must mark is_handoff=true and include wrong-role guidance.
    let rbac_diag = classify_bootstrap_failure(
        "ERROR: Current Azure identity lacks Microsoft.Authorization/roleAssignments/write\n\
         --- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---\n\
         az role assignment create --assignee-object-id \"00000000-0000-0000-0000-00000000a0e0\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"/subscriptions/s/acr\"\n\
         --- FDAI_PRIVILEGED_HANDOFF_END ---",
    );
    assert_eq!(rbac_diag.category, "rbac_role_assignment_denied");
    assert!(rbac_diag.is_handoff);
    assert!(rbac_diag
        .handoff_wrong_role_note_ko
        .as_deref()
        .unwrap_or("")
        .contains("Entra ID"));

    let entra_diag = classify_bootstrap_failure(
        "ERROR: Entra ID app registration failed: Authorization_RequestDenied\n\
         --- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---\n\
         APP_ID=$(az ad app create --display-name \"fdai-console-aca-1234\" --query appId -o tsv)\n\
         --- FDAI_PRIVILEGED_HANDOFF_END ---",
    );
    assert_eq!(entra_diag.category, "entra_app_permission_denied");
    assert!(entra_diag.is_handoff);
    assert!(entra_diag.handoff_wrong_role_note.is_some());

    let non_handoff = classify_bootstrap_failure("HTTP 429 Too Many Requests");
    assert!(!non_handoff.is_handoff);

    // 1b. Azure Policy blocks classify before generic rbac_denied and carry extracted evidence.
    let policy_diag = classify_bootstrap_failure(
        "ERROR: (RequestDisallowedByPolicy) Resource 'acr-test' was disallowed by policy.\n\
         Policy identifiers: '[{\"policyAssignment\":{\"name\":\"deny-public-endpoint\"}}]'\n\
         Forbidden"
    );
    assert_eq!(policy_diag.category, "azure_policy_denied");
    assert!(!policy_diag.is_handoff);
    let p_detail = policy_diag.error_detail.as_deref().unwrap_or("");
    assert!(p_detail.contains("RequestDisallowedByPolicy") && p_detail.contains("deny-public-endpoint"));

    // 1c. Generic rbac_denied extracts failed action/scope without losing AuthorizationFailed text.
    let rbac_generic = classify_bootstrap_failure(
        "AuthorizationFailed: The client does not have authorization to perform action 'Microsoft.Resources/subscriptions/resourceGroups/write' over scope '/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-demo'"
    );
    assert_eq!(rbac_generic.category, "rbac_denied");
    let r_detail = rbac_generic.error_detail.as_deref().unwrap_or("");
    assert!(r_detail.contains("Microsoft.Resources/subscriptions/resourceGroups/write") && r_detail.contains("rg-demo"));

    // 2. prepare_exec_spec_with_target validates and forwards --entra-app-id and passes --dry-run.
    let bad_spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some("rg-fdai-split"), resource_tags: None,
        vnet_name: None,
        vnet_cidr: None,
        network_access_mode: None,
        private_dns_mode: None,
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: Some("not-a-uuid"),
        console_owner_id: None,
        naming: None,
        planned_resources: None,
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: None,
        release_channel: None,
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    });
    assert_eq!(bad_spec.err(), Some("invalid_console_entra_app_id"));

    let valid_app_id = "11111111-2222-3333-4444-555555555555";
    let good_spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        deployment_mode: Some("production"),
        region: "koreacentral",
        subscription_id: Some("00000000-1111-2222-3333-444444444444"),
        resource_group: Some("rg-fdai-split"), resource_tags: None,
        vnet_name: None,
        vnet_cidr: None,
        network_access_mode: None,
        private_dns_mode: None,
        private_dns_resource_group: None,
        console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
        console_entra_app_id: Some(valid_app_id),
        console_owner_id: None,
        naming: None,
        planned_resources: None,
        release_hub_url: Some("https://hub.msfdai.com"),
        release_version: None,
        release_channel: None,
        edition: Some("lite-observe-alert"),
        default_lang: Some("ko"),
        stencil_profile_path: None,
        live_apply_requested: false,
    })
    .expect("valid console_entra_app_id spec should build");
    assert!(good_spec
        .argv
        .windows(2)
        .any(|w| w == ["--entra-app-id", valid_app_id]));
    let out = std::process::Command::new(&good_spec.script_path)
        .args(&good_spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
        .output()
        .expect("deploy-console-azure.sh --entra-app-id dry-run");
    assert!(
        out.status.success(),
        "--entra-app-id dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 3. Setup API validates console_entra_app_id and enforces 409 on verify_handoff when idle.
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, BootstrapDefaults::public_network());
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

    let (_, st_json) = send("GET", "/setup/api/status", vec![], None).await;
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();

    let (vh_code, vh_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(json!({ "action": "verify_handoff", "payload": {} }).to_string()),
    ).await;
    assert_eq!(vh_code, StatusCode::CONFLICT);
    assert_eq!(vh_json["error"], "no_active_handoff_to_verify");

    let (bad_code, bad_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "configure",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-aca",
                    "region": "koreacentral",
                    "console_entra_app_id": "invalid-guid"
                }
            })
            .to_string(),
        ),
    ).await;
    assert_eq!(bad_code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_json["error"], "invalid_console_entra_app_id");

    let (ok_code, ok_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "install",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-aca",
                    "region": "koreacentral",
                    "console_entra_app_id": valid_app_id
                }
            })
            .to_string(),
        ),
    ).await;
    assert_eq!(ok_code, StatusCode::OK);
    assert_eq!(ok_json["guided_profile"]["console_entra_app_id"], valid_app_id);
    assert_eq!(ok_json["review"]["target"]["console_entra_app_id"], valid_app_id);

    srv.abort();
}
