//! End-to-end verification of `AcaWorkloadExecutor` + `AgentReconciler` + live `fdai-hub`
//! against mock Azure ARM Container Apps and Console health/Easy-Auth servers.

use fdai_agent::aca_executor::{AcaTargetConfig, AcaWorkloadExecutor};
use fdai_agent::azure_auth::StaticTokenProvider;
use fdai_agent::reconciler::{AgentReconciler, ReconcileOutcome, ReconcilerConfig};
use fdai_hub::hub_routes::build_lifecycle_hub_router_with_state;
use fdai_hub::hub_state::{AcceptedCatalogRelease, AcceptedCatalogState, LifecycleHubState};
use fdai_http_runtime::axum::extract::{Path, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::routing::{get, post};
use fdai_http_runtime::axum::{Json, Router};
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const TEST_SUB: &str = "11111111-2222-3333-4444-555555555555";
const TEST_RG: &str = "rg-fdai-aca-test";
const TEST_REGISTRY: &str = "crtest.azurecr.io";

#[derive(Clone)]
struct MockAppState {
    image: String,
    rev_num: u64,
    provisioning_state: String,
    registries: Vec<String>,
    env: Vec<Value>,
    secrets: Vec<Value>,
}

#[derive(Clone, Default)]
struct MockArmState {
    apps: Arc<Mutex<BTreeMap<String, MockAppState>>>,
    patch_order: Arc<Mutex<Vec<(String, String)>>>,
    imported_images: Arc<Mutex<Vec<(String, String, String)>>>,
    import_targets: Arc<Mutex<Vec<Value>>>,
    fail_import: Arc<AtomicBool>,
    fail_import_later: Arc<AtomicBool>,
    console_healthy: Arc<AtomicBool>,
    console_fail_open_auth: Arc<AtomicBool>,
}

async fn mock_import_acr_image(
    State(st): State<MockArmState>,
    Path((_sub, _rg, acr_name)): Path<(String, String, String)>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
    Json(body): Json<Value>,
) -> fdai_http_runtime::axum::response::Response {
    use fdai_http_runtime::axum::response::IntoResponse as _;
    if st.fail_import.load(Ordering::SeqCst) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": { "message": "source registry pull denied" } })),
        )
            .into_response();
    }
    let named = |key: &str| body[key].as_array().is_some_and(|names| !names.is_empty());
    if !named("targetTags") && !named("untaggedTargetRepositories") {
        let error = json!({ "error": { "message": "Missing property parameters.TargetTags" } });
        return (StatusCode::BAD_REQUEST, Json(error)).into_response();
    }
    let src_uri = body
        .pointer("/source/registryUri")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let src_img = body
        .pointer("/source/sourceImage")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    st.imported_images
        .lock()
        .unwrap()
        .push((acr_name, src_uri, src_img));
    st.import_targets.lock().unwrap().push(json!([body["targetTags"], body["untaggedTargetRepositories"]]));
    // Azure accepts the copy, and reports its end at this address.
    let host = headers.get("host").and_then(|host| host.to_str().ok()).unwrap_or_default();
    (StatusCode::ACCEPTED, [("location", format!("http://{host}/operation"))]).into_response()
}

async fn mock_get_app(
    State(st): State<MockArmState>,
    Path((_sub, _rg, app_name)): Path<(String, String, String)>,
) -> (StatusCode, Json<Value>) {
    let guard = st.apps.lock().unwrap();
    let Some(app) = guard.get(&app_name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "app not found" } })),
        );
    };
    let rev = format!("{app_name}--{:07}", app.rev_num);
    let regs: Vec<Value> = app
        .registries
        .iter()
        .map(|s| json!({ "server": s }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "name": app_name,
            "properties": {
                "provisioningState": app.provisioning_state,
                "latestRevisionName": rev,
                "latestReadyRevisionName": rev,
                "configuration": {
                    "activeRevisionsMode": "Single",
                    "registries": regs
                },
                "template": {
                    "containers": [
                        {
                            "name": app_name,
                            "image": app.image,
                            "env": app.env
                        }
                    ]
                }
            }
        })),
    )
}

async fn mock_list_secrets(
    State(st): State<MockArmState>,
    Path((_sub, _rg, app_name)): Path<(String, String, String)>,
) -> (StatusCode, Json<Value>) {
    let guard = st.apps.lock().unwrap();
    let Some(app) = guard.get(&app_name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "app not found" } })),
        );
    };
    (StatusCode::OK, Json(json!({ "value": app.secrets })))
}

async fn mock_patch_app(
    State(st): State<MockArmState>,
    Path((_sub, _rg, app_name)): Path<(String, String, String)>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let new_img = body
        .pointer("/properties/template/containers/0/image")
        .and_then(Value::as_str)
        .map(String::from);
    let new_env = body
        .pointer("/properties/template/containers/0/env")
        .and_then(Value::as_array)
        .cloned();
    let new_secrets = body
        .pointer("/properties/configuration/secrets")
        .and_then(Value::as_array)
        .cloned();
    {
        let mut guard = st.apps.lock().unwrap();
        let Some(app) = guard.get_mut(&app_name) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": { "message": "app not found" } })),
            );
        };
        if let Some(ref img) = new_img {
            app.image = img.clone();
        }
        if let Some(envs) = new_env {
            app.env = envs;
        }
        if let Some(secs) = new_secrets {
            app.secrets = secs;
        }
        app.rev_num += 1;
    }
    if app_name == "ca-fdai-console-v1" && new_img.as_deref().is_some_and(|i| i.ends_with(":0.5.3")) {
        st.console_fail_open_auth.store(false, Ordering::SeqCst);
        st.console_healthy.store(true, Ordering::SeqCst);
    }
    st.patch_order
        .lock()
        .unwrap()
        .push((app_name.clone(), new_img.unwrap_or_default()));
    mock_get_app(State(st), Path((String::new(), String::new(), app_name))).await
}

async fn spawn_mock_arm_and_console(state: MockArmState) -> (String, String) {
    let arm_router = Router::new()
        .route(
            "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.App/containerApps/{app}",
            get(mock_get_app).patch(mock_patch_app),
        )
        .route(
            "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.App/containerApps/{app}/listSecrets",
            post(mock_list_secrets),
        )
        .route(
            "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.ContainerRegistry/registries/{acr}/importImage",
            post(mock_import_acr_image),
        )
        .route(
            "/operation",
            get(|State(st): State<MockArmState>| async move {
                if st.fail_import_later.load(Ordering::SeqCst) {
                    (StatusCode::NOT_FOUND, Json(json!({ "error": { "message": "manifest unknown" } })))
                } else {
                    (StatusCode::OK, Json(json!({})))
                }
            }),
        )
        .with_state(state.clone());
    let arm_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let arm_addr = arm_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(arm_listener, arm_router).await;
    });

    let console_router = Router::new()
        .route(
            "/healthz",
            get(|State(st): State<MockArmState>| async move {
                if st.console_healthy.load(Ordering::SeqCst) {
                    (StatusCode::OK, Json(json!({ "status": "ok" })))
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "status": "unhealthy" })))
                }
            }),
        )
        .route(
            "/readyz",
            get(|State(st): State<MockArmState>| async move {
                if st.console_healthy.load(Ordering::SeqCst) {
                    (StatusCode::OK, Json(json!({ "status": "ready" })))
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "status": "not_ready" })))
                }
            }),
        )
        .route(
            "/api/v1/meta",
            get(|State(st): State<MockArmState>| async move {
                if st.console_fail_open_auth.load(Ordering::SeqCst) {
                    (StatusCode::OK, Json(json!({ "leak": true })))
                } else {
                    (StatusCode::UNAUTHORIZED, Json(json!({ "error": "auth_required" })))
                }
            }),
        )
        .with_state(state);
    let console_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let console_addr = console_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(console_listener, console_router).await;
    });

    (format!("http://{arm_addr}"), format!("http://{console_addr}"))
}

async fn spawn_hub_with_release(
    installation_id: &str,
    inst_pub_b64: &str,
    release_id: &str,
    images: Vec<Value>,
) -> (String, String, String, Arc<LifecycleHubState>) {
    spawn_hub_with_release_and_source(installation_id, inst_pub_b64, release_id, images, None).await
}

async fn spawn_hub_with_release_and_source(
    installation_id: &str,
    inst_pub_b64: &str,
    release_id: &str,
    images: Vec<Value>,
    source_registry: Option<String>,
) -> (String, String, String, Arc<LifecycleHubState>) {
    let hub_state = LifecycleHubState::open_ephemeral_with_dev_channel("http://127.0.0.1:8022", true);
    {
        let mut data = hub_state.data.write().unwrap();
        let mut channels = BTreeMap::new();
        channels.insert(String::from("DEV"), vec![release_id.to_string()]);
        data.accepted_catalog = Some(AcceptedCatalogState {
            revision: 1,
            sha256: format!("sha256:{}", "0".repeat(64)),
            expires_at: String::from("2027-01-01T00:00:00Z"),
            releases: vec![AcceptedCatalogRelease {
                release_id: release_id.to_string(),
                digest: format!("sha256:{}", "a".repeat(64)),
                source_commit: String::from("0000000000000000000000000000000000000000"),
                platform_tag: String::from("linux/amd64"),
                channels: vec![String::from("DEV")],
                recalled: false,
                schema_target: Some(1),
                schema_range: None,
                images,
                source_registry,
                recall_notices: Vec::new(),
            }],
            channels,
        });
        data.installations.insert(
            installation_id.to_string(),
            fdai_hub::hub_state::InstallationRecord {
                installation_id: installation_id.to_string(),
                enrollment: String::from("enrolled"),
                installation_key_id: String::from("test-inst-kid"),
                installation_public_key_b64: Some(inst_pub_b64.to_string()),
                channel: String::from("DEV"),
                version_range: String::from("*"),
                region: String::from("koreacentral"),
                allowed_regions: vec![String::from("koreacentral")],
                windows: Vec::new(),
                plan_duration_minutes: 60,
                upgrade_policy: String::from("auto"),
                approved_target_release: None,
                product: Some(String::from("fdai-console")),
                settings_digest: String::from("set-1"),
                configuration_digest: String::from("cfg-1"),
                reported_at: String::from("2026-12-16T00:00:00Z"),
                schema_revision: 1,
                current_release: Some(String::from("0.5.3")),
                health: Some(String::from("healthy")),
                entities: vec![fdai_hub::hub_state::EntityRecord {
                    entity_id: format!("{installation_id}-core"),
                    kind: String::from("application"),
                    managed: true,
                    ownership_gap: None,
                    release_id: Some(String::from("0.5.3")),
                    health: Some(String::from("healthy")),
                }],
                suppressions: Vec::new(),
                last_evaluation: None,
                plan_sequence: 0,
                console_url: Some(String::from("https://console.example.test")),
                current_edition: Some(String::from("lite-observe-alert")),
                desired_edition: None,
                approved_target_edition: None,
                allow_trial_watermark_upgrade: false,
                override_maintenance_window: false,
                desired_stencil_panels: Vec::new(),
                database_mode: Some(String::from("managed")),
                entitlement_status: Some(String::from("lite-free")),
                observed_workloads: vec![
                    String::from("core-control-plane"),
                    String::from("operator-service"),
                    String::from("console-v1"),
                ],
                applied_command_ids: Vec::new(),
                command_block_reason: None,
            },
        );
        hub_state
            .evaluate_and_plan_locked(&mut data, installation_id)
            .expect("evaluate plan");
    }

    let hub_key_id = hub_state.hub_key_id.clone();
    let hub_pub_b64 = hub_state.hub_public_key_b64.clone();
    let router = build_lifecycle_hub_router_with_state(Arc::clone(&hub_state));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, router).await;
    });
    (format!("http://{addr}"), hub_key_id, hub_pub_b64, hub_state)
}

fn temp_agent_files(prefix: &str) -> (PathBuf, PathBuf, String) {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("fdai-aca-e2e-{prefix}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let key_file = dir.join("agent.pkcs8");
    let journal_file = dir.join("journal.json");
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    std::fs::write(&key_file, doc.as_ref()).unwrap();
    let kp = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
    let pub_b64 = B64.encode(kp.public_key().as_ref());
    (key_file, journal_file, pub_b64)
}

fn initial_mock_apps() -> MockArmState {
    let mut apps = BTreeMap::new();
    for (app, img) in [
        ("ca-fdai-core", format!("{TEST_REGISTRY}/fdai-core-control-plane:0.5.3")),
        ("ca-fdai-operator-api", format!("{TEST_REGISTRY}/fdai-operator-service:0.5.3")),
        ("ca-fdai-console-v1", format!("{TEST_REGISTRY}/fdai-console-v1:0.5.3")),
    ] {
        apps.insert(
            app.to_string(),
            MockAppState {
                image: img,
                rev_num: 1,
                provisioning_state: String::from("Succeeded"),
                registries: vec![TEST_REGISTRY.to_string()],
                env: vec![
                    json!({"name": "FDAI_STENCIL_EDITION", "value": "lite-observe-alert"}),
                    json!({"name": "FDAI_STENCIL_ID", "value": "lite-observe-alert"}),
                    json!({"name": "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS", "value": "1"}),
                ],
                secrets: vec![
                    json!({"name": "fdai-database-url", "value": "postgres://existing-secret"}),
                    json!({"name": "operator-control-token", "value": "existing-token"}),
                ],
            },
        );
    }
    MockArmState {
        apps: Arc::new(Mutex::new(apps)),
        patch_order: Arc::new(Mutex::new(Vec::new())),
        imported_images: Arc::new(Mutex::new(Vec::new())),
        import_targets: Arc::default(),
        fail_import: Arc::new(AtomicBool::new(false)),
        fail_import_later: Arc::default(),
        console_healthy: Arc::new(AtomicBool::new(true)),
        console_fail_open_auth: Arc::new(AtomicBool::new(false)),
    }
}

#[tokio::test]
async fn aca_upgrade_full_lifecycle_succeeds_in_dependency_order_and_verifies_easy_auth() {
    let mock_arm = initial_mock_apps();
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;
    let (key_file, journal_file, inst_pub_b64) = temp_agent_files("ok");
    let dg_core = format!("sha256:{}", "1".repeat(64));
    let dg_op = format!("sha256:{}", "2".repeat(64));
    let dg_con = format!("sha256:{}", "3".repeat(64));

    let (hub_url, hub_key_id, hub_pub_b64, hub_state) = spawn_hub_with_release(
        "inst-aca-1",
        &inst_pub_b64,
        "0.5.4",
        vec![
            json!({ "component": "core-control-plane", "image_digest": dg_core }),
            json!({ "component": "operator-service", "image_digest": dg_op }),
            json!({ "component": "console-v1", "image_digest": dg_con }),
        ],
    )
    .await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url,
        installation_id: String::from("inst-aca-1"),
        namespace: String::from("fdai"),
        registry_prefix: TEST_REGISTRY.to_string(),
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_pub_b64,
        allowed_entities: BTreeSet::from([String::from("inst-aca-1-core")]),
        journal_path: journal_file,
        key_file,
        poll_interval_secs: 1,
        rollout_timeout_secs: 20,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })
    .unwrap();

    let outcome = reconciler.reconcile_once(&executor).await.unwrap();
    assert!(
        matches!(outcome, ReconcileOutcome::Applied { ref target_release_id, .. } if target_release_id == "0.5.4"),
        "expected Applied(0.5.4), got {outcome:?}"
    );

    // Dependency rollout order MUST be core -> operator -> console-v1.
    let order: Vec<String> = mock_arm
        .patch_order
        .lock()
        .unwrap()
        .iter()
        .map(|(app, _)| app.clone())
        .collect();
    assert_eq!(order, vec!["ca-fdai-core", "ca-fdai-operator-api", "ca-fdai-console-v1"]);

    let data = hub_state.data.read().unwrap();
    let inst = data.installations.get("inst-aca-1").unwrap();
    assert_eq!(inst.current_release.as_deref(), Some("0.5.4"));
    assert_eq!(inst.health.as_deref(), Some("healthy"));
}

#[tokio::test]
async fn aca_edition_upgrade_stages_carrier_preserving_secrets_updates_console_and_operator_and_rolls_back() {
    use fdai_agent::executor::WorkloadExecutor as _;

    let mock_arm = initial_mock_apps();
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let prev = executor.snapshot_current_stencil_env("fdai").await.unwrap();
    assert_eq!(prev.get("FDAI_STENCIL_EDITION").map(String::as_str), Some("lite-observe-alert"));

    let target_env = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("full-enterprise")),
        (String::from("FDAI_STENCIL_ID"), String::from("full-enterprise")),
        (String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1")),
    ]);
    let handoff = json!({ "carrier_b64": B64.encode(b"opaque-enterprise-carrier") });
    let msg = executor
        .apply_stencil_env("fdai", &target_env, Some(&handoff), 15)
        .await
        .unwrap();
    assert!(msg.contains("console="));
    assert!(msg.contains("operator="));
    assert!(msg.contains("core_carrier="));

    // Verify existing Core secrets were preserved alongside staged-entitlement-carrier
    {
        let apps = mock_arm.apps.lock().unwrap();
        let core_secrets = &apps["ca-fdai-core"].secrets;
        assert!(core_secrets.iter().any(|s| s["name"] == "fdai-database-url" && s["value"] == "postgres://existing-secret"));
        assert!(core_secrets.iter().any(|s| s["name"] == "operator-control-token" && s["value"] == "existing-token"));
        assert!(core_secrets.iter().any(|s| s["name"] == "staged-entitlement-carrier"));
        // Verify BOTH console-v1 and operator-service converged to full-enterprise
        for app_name in ["ca-fdai-console-v1", "ca-fdai-operator-api"] {
            assert!(
                apps[app_name]
                    .env
                    .iter()
                    .any(|e| e["name"] == "FDAI_STENCIL_EDITION" && e["value"] == "full-enterprise"),
                "{app_name} missing full-enterprise stencil env"
            );
        }
    }

    let obs = executor
        .observe_stencil_env("fdai", "full-enterprise", &target_env, 15)
        .await
        .unwrap();
    assert!(obs.healthy, "expected healthy ACA stencil observation: {}", obs.summary);

    // Rollback restores Lite on both console-v1 & operator-service while preserving Core's entitlement secret
    let rb = executor.rollback_stencil_env("fdai", &prev, 15).await.unwrap();
    assert!(rb.healthy, "expected healthy rollback: {}", rb.summary);
    {
        let apps = mock_arm.apps.lock().unwrap();
        assert!(apps["ca-fdai-core"].secrets.iter().any(|s| s["name"] == "staged-entitlement-carrier"));
        for app_name in ["ca-fdai-console-v1", "ca-fdai-operator-api"] {
            assert!(
                apps[app_name]
                    .env
                    .iter()
                    .any(|e| e["name"] == "FDAI_STENCIL_EDITION" && e["value"] == "lite-observe-alert"),
                "{app_name} not rolled back to lite-observe-alert"
            );
        }
    }
}

#[tokio::test]
async fn aca_upgrade_rolls_back_in_reverse_order_when_easy_auth_boundary_fails_open() {
    let mock_arm = initial_mock_apps();
    // Simulate a broken console revision that exposes /api/v1/meta unauthenticated (HTTP 200).
    mock_arm.console_fail_open_auth.store(true, Ordering::SeqCst);
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;
    let (key_file, journal_file, inst_pub_b64) = temp_agent_files("rb");

    let (hub_url, hub_key_id, hub_pub_b64, hub_state) = spawn_hub_with_release(
        "inst-aca-rb",
        &inst_pub_b64,
        "0.5.5",
        vec![
            json!({ "component": "core-control-plane", "image_digest": format!("sha256:{}", "4".repeat(64)) }),
            json!({ "component": "operator-service", "image_digest": format!("sha256:{}", "5".repeat(64)) }),
            json!({ "component": "console-v1", "image_digest": format!("sha256:{}", "6".repeat(64)) }),
        ],
    )
    .await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url,
        installation_id: String::from("inst-aca-rb"),
        namespace: String::from("fdai"),
        registry_prefix: TEST_REGISTRY.to_string(),
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_pub_b64,
        allowed_entities: BTreeSet::from([String::from("inst-aca-rb-core")]),
        journal_path: journal_file,
        key_file,
        poll_interval_secs: 1,
        rollout_timeout_secs: 1,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })
    .unwrap();

    let outcome = reconciler.reconcile_once(&executor).await.unwrap();
    assert!(
        matches!(outcome, ReconcileOutcome::RolledBack { .. }),
        "expected RolledBack on fail-open auth boundary, got {outcome:?}"
    );

    let apps = mock_arm.apps.lock().unwrap();
    assert_eq!(
        apps.get("ca-fdai-console-v1").unwrap().image,
        format!("{TEST_REGISTRY}/fdai-console-v1:0.5.3")
    );
    let data = hub_state.data.read().unwrap();
    let inst = data.installations.get("inst-aca-rb").unwrap();
    assert_eq!(inst.current_release.as_deref(), Some("0.5.3"));
    assert!(!inst.suppressions.is_empty(), "failure rollback must add suppression");
}

#[tokio::test]
async fn aca_dry_run_blocks_unconfigured_registry_without_mutating_apps() {
    let mock_arm = initial_mock_apps();
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;
    let (key_file, journal_file, inst_pub_b64) = temp_agent_files("dryfail");

    let (hub_url, hub_key_id, hub_pub_b64, _hub_state) = spawn_hub_with_release(
        "inst-aca-dry",
        &inst_pub_b64,
        "0.5.6",
        vec![json!({ "component": "console-v1", "image_digest": format!("sha256:{}", "7".repeat(64)) })],
    )
    .await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url,
        installation_id: String::from("inst-aca-dry"),
        namespace: String::from("fdai"),
        registry_prefix: String::from("untrusted-registry.azurecr.io"),
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_pub_b64,
        allowed_entities: BTreeSet::from([String::from("inst-aca-dry-core")]),
        journal_path: journal_file,
        key_file,
        poll_interval_secs: 1,
        rollout_timeout_secs: 10,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })
    .unwrap();

    let outcome = reconciler.reconcile_once(&executor).await.unwrap();
    assert!(
        matches!(outcome, ReconcileOutcome::Failed { ref reason_code, .. } if reason_code == "dry_run_failed"),
        "expected dry_run_failed, got {outcome:?}"
    );
    assert!(
        mock_arm.patch_order.lock().unwrap().is_empty(),
        "dry-run rejection must perform zero ARM mutations"
    );
}

#[tokio::test]
async fn aca_upgrade_imports_digest_pinned_images_across_acr_before_rollout() {
    let mock_arm = initial_mock_apps();
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;
    let (key_file, journal_file, inst_pub_b64) = temp_agent_files("xacr-ok");
    let dg_core = format!("sha256:{}", "a".repeat(64));
    let dg_op = format!("sha256:{}", "b".repeat(64));
    let dg_con = format!("sha256:{}", "c".repeat(64));

    let (hub_url, hub_key_id, hub_pub_b64, hub_state) = spawn_hub_with_release_and_source(
        "inst-aca-xacr",
        &inst_pub_b64,
        "0.5.7",
        vec![
            json!({ "component": "core-control-plane", "image_digest": dg_core }),
            json!({ "component": "operator-service", "image_digest": dg_op }),
            json!({ "component": "console-v1", "image_digest": dg_con }),
        ],
        Some(String::from("crvendor.azurecr.io")),
    )
    .await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url,
        installation_id: String::from("inst-aca-xacr"),
        namespace: String::from("fdai"),
        registry_prefix: TEST_REGISTRY.to_string(),
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_pub_b64,
        allowed_entities: BTreeSet::from([String::from("inst-aca-xacr-core")]),
        journal_path: journal_file,
        key_file,
        poll_interval_secs: 1,
        rollout_timeout_secs: 20,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })
    .unwrap();

    let outcome = reconciler.reconcile_once(&executor).await.unwrap();
    assert!(
        matches!(outcome, ReconcileOutcome::Applied { ref target_release_id, .. } if target_release_id == "0.5.7"),
        "expected Applied(0.5.7), got {outcome:?}"
    );

    let imports = mock_arm.imported_images.lock().unwrap().clone();
    assert_eq!(imports.len(), 3, "all 3 digest-pinned images must be imported into customer ACR");
    assert_eq!(imports[0], (String::from("crtest"), String::from("crvendor.azurecr.io"), format!("fdai-core-control-plane@{dg_core}")));
    assert_eq!(imports[1], (String::from("crtest"), String::from("crvendor.azurecr.io"), format!("fdai-operator-service@{dg_op}")));
    assert_eq!(imports[2], (String::from("crtest"), String::from("crvendor.azurecr.io"), format!("fdai-console-v1@{dg_con}")));

    let data = hub_state.data.read().unwrap();
    assert_eq!(data.installations.get("inst-aca-xacr").unwrap().current_release.as_deref(), Some("0.5.7"));
}

/// One update of one image from the registry `source`.
async fn update_from(
    mock_arm: &MockArmState,
    installation: &str,
    release: &str,
    source: &str,
    (component, digest): (&str, &str),
) -> ReconcileOutcome {
    let (arm_url, console_url) = spawn_mock_arm_and_console(mock_arm.clone()).await;
    let (key_file, journal_file, inst_pub_b64) = temp_agent_files(installation);

    let (hub_url, hub_key_id, hub_pub_b64, _hub_state) = spawn_hub_with_release_and_source(
        installation,
        &inst_pub_b64,
        release,
        vec![json!({ "component": component, "image_digest": digest })],
        Some(source.to_string()),
    )
    .await;

    let mut aca_cfg = AcaTargetConfig::default_console_stack(
        TEST_SUB.to_string(),
        TEST_RG.to_string(),
        Some(console_url),
    );
    aca_cfg.arm_base_url = arm_url;
    aca_cfg.poll_ready_interval_ms = 10;
    let executor =
        AcaWorkloadExecutor::new(aca_cfg, Arc::new(StaticTokenProvider::new("mock-arm-token")))
            .unwrap();

    let reconciler = AgentReconciler::new(ReconcilerConfig {
        hub_url,
        installation_id: installation.to_string(),
        namespace: String::from("fdai"),
        registry_prefix: TEST_REGISTRY.to_string(),
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_pub_b64,
        allowed_entities: BTreeSet::from([format!("{installation}-core")]),
        journal_path: journal_file,
        key_file,
        poll_interval_secs: 1,
        rollout_timeout_secs: 10,
        dry_run_only: false,
        max_cycles: Some(1),
        ..ReconcilerConfig::default()
    })
    .unwrap();

    reconciler.reconcile_once(&executor).await.unwrap()
}

#[tokio::test]
async fn aca_upgrade_fails_closed_with_zero_mutations_when_cross_acr_import_fails() {
    let digest = format!("sha256:{}", "d".repeat(64));
    // Azure can refuse the copy at once, or accept it and report the failure later.
    for (installation, later) in [("inst-aca-xacr-fail", false), ("inst-aca-xacr-late", true)] {
        let mock_arm = initial_mock_apps();
        mock_arm.fail_import.store(!later, Ordering::SeqCst);
        mock_arm.fail_import_later.store(later, Ordering::SeqCst);
        let outcome =
            update_from(&mock_arm, installation, "0.5.8", "crvendor.azurecr.io", ("console-v1", &digest)).await;
        assert!(
            matches!(outcome, ReconcileOutcome::Failed { ref reason_code, .. } if reason_code == "image_sync_failed"),
            "expected image_sync_failed, got {outcome:?}"
        );
        assert!(
            mock_arm.patch_order.lock().unwrap().is_empty(),
            "failed cross-ACR import must mutate zero ACA apps"
        );
    }
}

/// A registry with the published `fdai-core-control-plane` image of release 0.6.94 and its signature.
async fn spawn_signed_registry() -> String {
    const FILES: &str = "/../../crates/adapters/fdai-http-runtime/src/image_signature";
    let read = |name: &str| std::fs::read(format!("{}{FILES}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let (manifest, bundle) = (read("test_signature_manifest.json"), read("test_bundle.json"));
    let router = Router::new()
        .route(
            "/v2/fdai-core-control-plane/referrers/{digest}",
            get(|| async {
                Json(json!({ "manifests": [{
                    "artifactType": "application/vnd.dev.sigstore.bundle.v0.3+json",
                    "digest": SIGNATURE,
                }] }))
            }),
        )
        .route("/v2/fdai-core-control-plane/manifests/{digest}", get(|| async { manifest }))
        .route("/v2/fdai-core-control-plane/blobs/{digest}", get(|| async { bundle }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { fdai_http_runtime::axum::serve(listener, router).await });
    host
}

const SIGNED_IMAGE: &str = "sha256:a8f9072c15ce3bb152df0a9ebd3a090b68a15141989276c404f4047143e1f414";
const SIGNATURE: &str = "sha256:387a72a45ad35546d092308119815b389fe3b1eb6ad69319864df5327a465bcf";

#[tokio::test]
async fn aca_upgrade_checks_the_image_signature_and_copies_it_with_the_image() {
    let registry = spawn_signed_registry().await;
    let mock_arm = initial_mock_apps();
    let image = ("core-control-plane", SIGNED_IMAGE);
    let outcome = update_from(&mock_arm, "inst-aca-signed", "0.6.94", &registry, image).await;
    assert!(matches!(outcome, ReconcileOutcome::Applied { .. }), "expected Applied, got {outcome:?}");
    let copied: Vec<String> = mock_arm.imported_images.lock().unwrap().iter().map(|copy| copy.2.clone()).collect();
    assert_eq!(copied, [SIGNED_IMAGE, SIGNATURE].map(|digest| format!("fdai-core-control-plane@{digest}")));
    // The image gets the release tag. The signature gets none, because a tag would look like a release.
    assert_eq!(
        *mock_arm.import_targets.lock().unwrap(),
        [json!([["fdai-core-control-plane:0.6.94"], null]), json!([[], ["fdai-core-control-plane"]])]
    );

    // The same signature on another image: nothing is copied and no app changes.
    let mock_arm = initial_mock_apps();
    let other = format!("sha256:{}", "d".repeat(64));
    let image = ("core-control-plane", other.as_str());
    let outcome = update_from(&mock_arm, "inst-aca-unsigned", "0.6.94", &registry, image).await;
    assert!(
        matches!(outcome, ReconcileOutcome::Failed { ref reason_code, .. } if reason_code == "image_signature_refused"),
        "expected image_signature_refused, got {outcome:?}"
    );
    assert!(mock_arm.imported_images.lock().unwrap().is_empty());
    assert!(mock_arm.patch_order.lock().unwrap().is_empty());
}

#[test]
fn aca_config_rejects_local_lookalike_hosts() {
    let config = |console_url: &str, arm_url: &str| {
        let mut cfg = AcaTargetConfig::default_console_stack(
            TEST_SUB.to_string(),
            TEST_RG.to_string(),
            Some(console_url.to_string()),
        );
        cfg.arm_base_url = arm_url.to_string();
        cfg.validate()
    };
    let (console, arm) = ("http://127.0.0.1:5290", "http://localhost:8080");
    assert_eq!(config(console, arm), Ok(()));
    assert!(config(console, "http://127.0.0.1.evil.example").is_err());
    assert!(config("http://localhost.evil.example", arm).is_err());
}
