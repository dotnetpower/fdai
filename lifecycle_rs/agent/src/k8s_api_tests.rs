// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mock Kubernetes API server tests for the native in-cluster executor: request construction
//! (method, path, query, content-type, bearer, patch bodies) and response parsing.

use super::*;
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::{IntoResponse, Response};
use fdai_http_runtime::axum::Router;
use std::sync::Mutex;

#[derive(Clone, Debug)]
struct Recorded {
    method: String,
    path_and_query: String,
    content_type: String,
    authorization: String,
    body: Value,
}

#[derive(Default)]
struct MockApi {
    deployments: Mutex<BTreeMap<String, Value>>,
    requests: Mutex<Vec<Recorded>>,
    /// When set, patches are accepted but the rollout never converges.
    stuck: Mutex<bool>,
}

fn deployment(name: &str, container: &str, image: &str) -> Value {
    json!({
        "metadata": {"name": name, "generation": 3},
        "spec": {"replicas": 2, "template": {"spec": {"containers": [
            {"name": container, "image": image, "env": [
                {"name": "FDAI_STENCIL_EDITION", "value": "lite-observe-alert"},
                {"name": "UNRELATED", "value": "x"}
            ]}
        ]}}},
        "status": {"observedGeneration": 3, "replicas": 2, "updatedReplicas": 2, "availableReplicas": 2},
    })
}

/// Applies a strategic-merge patch for containers[name].{image,env} the way the API server would.
fn apply_smp(doc: &mut Value, patch: &Value) {
    let Some(pcs) = patch.pointer("/spec/template/spec/containers").and_then(Value::as_array) else {
        return;
    };
    let Some(containers) = doc.pointer_mut("/spec/template/spec/containers").and_then(Value::as_array_mut) else {
        return;
    };
    for pc in pcs {
        let name = pc["name"].as_str().unwrap_or_default();
        let Some(c) = containers.iter_mut().find(|c| c["name"] == name) else {
            continue;
        };
        if let Some(img) = pc.get("image") {
            c["image"] = img.clone();
        }
        if let Some(penv) = pc.get("env").and_then(Value::as_array) {
            let mut env = c["env"].as_array().cloned().unwrap_or_default();
            for e in penv {
                env.retain(|x| x["name"] != e["name"]);
                if e.get("$patch").and_then(Value::as_str) != Some("delete") {
                    let mut entry = e.clone();
                    if let Some(obj) = entry.as_object_mut() {
                        obj.retain(|_, v| !v.is_null());
                    }
                    env.push(entry);
                }
            }
            c["env"] = Value::Array(env);
        }
    }
    let gen = doc.pointer("/metadata/generation").and_then(Value::as_u64).unwrap_or(1) + 1;
    doc["metadata"]["generation"] = json!(gen);
}

async fn handler(State(api): State<Arc<MockApi>>, req: Request) -> Response {
    let method = req.method().to_string();
    let pq = req.uri().path_and_query().map(|p| p.to_string()).unwrap_or_default();
    let path = req.uri().path().to_string();
    let (content_type, authorization) = {
        let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        (header("content-type"), header("authorization"))
    };
    let bytes = fdai_http_runtime::axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if let Ok(mut r) = api.requests.lock() {
        r.push(Recorded { method: method.clone(), path_and_query: pq.clone(), content_type, authorization: authorization.clone(), body: body.clone() });
    }
    if authorization != "Bearer test-token" {
        return (StatusCode::UNAUTHORIZED, r#"{"kind":"Status","reason":"Unauthorized","message":"no token"}"#).into_response();
    }
    let mut deps = match api.deployments.lock() {
        Ok(d) => d,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if path == "/apis/apps/v1/namespaces/fdai/deployments" && method == "GET" {
        let items: Vec<Value> = deps.values().cloned().collect();
        return Json(json!({"kind": "DeploymentList", "items": items}));
    }
    if path.starts_with("/api/v1/namespaces/fdai/secrets/") && method == "PATCH" {
        return Json(body);
    }
    let Some(name) = path.strip_prefix("/apis/apps/v1/namespaces/fdai/deployments/") else {
        return (StatusCode::NOT_FOUND, r#"{"message":"not found"}"#).into_response();
    };
    let Some(doc) = deps.get_mut(name) else {
        return (StatusCode::NOT_FOUND, r#"{"kind":"Status","reason":"NotFound","message":"deployments not found"}"#).into_response();
    };
    match method.as_str() {
        "GET" => Json(doc.clone()),
        "PATCH" => {
            let mut next = doc.clone();
            apply_smp(&mut next, &body);
            if !pq.contains("dryRun=All") {
                let stuck = api.stuck.lock().map(|g| *g).unwrap_or(false);
                if !stuck {
                    next["status"]["observedGeneration"] = next["metadata"]["generation"].clone();
                }
                *doc = next.clone();
            }
            Json(next)
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

#[allow(non_snake_case)]
fn Json(v: Value) -> Response {
    (StatusCode::OK, [("content-type", "application/json")], Body::from(v.to_string())).into_response()
}

async fn start_mock() -> Result<(Arc<MockApi>, K8sApiExecutor, tokio::task::JoinHandle<()>), String> {
    let api = Arc::new(MockApi::default());
    if let Ok(mut d) = api.deployments.lock() {
        for comp in ["console-v1", "operator-service", "core-control-plane"] {
            let (deploy, container) = component_k8s_names(comp);
            d.insert(deploy.clone(), deployment(&deploy, &container, &format!("acr.io/fdai-{comp}@sha256:{}", "a".repeat(64))));
        }
    }
    let app = Router::new().fallback(handler).with_state(Arc::clone(&api));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let client = K8sApiClient::with_base_url(&format!("http://127.0.0.1:{port}"), Some(String::from("test-token")))?;
    let mut exec = K8sApiExecutor::new(client, None);
    exec.rollout_poll_interval = Duration::from_millis(20);
    Ok((api, exec, srv))
}

fn requests(api: &MockApi) -> Vec<Recorded> {
    api.requests.lock().map(|r| r.clone()).unwrap_or_default()
}

#[test]
fn patch_bodies_target_named_container_only() {
    let img = image_patch_body("console-v1", "r/fdai-console-v1@sha256:abc");
    assert_eq!(img["spec"]["template"]["spec"]["containers"][0]["name"], "console-v1");
    assert_eq!(img["spec"]["template"]["spec"]["containers"][0]["image"], "r/fdai-console-v1@sha256:abc");
    let env = env_patch_body("operator", &[("A".into(), Some(json!("1"))), ("B".into(), None)]);
    let entries = &env["spec"]["template"]["spec"]["containers"][0]["env"];
    assert_eq!(entries[0], json!({"name": "A", "value": "1", "valueFrom": null}));
    assert_eq!(entries[1], json!({"name": "B", "$patch": "delete"}));
    assert_eq!(deployment_path("fdai", "fdai-console-v1"), "/apis/apps/v1/namespaces/fdai/deployments/fdai-console-v1");
}

#[test]
fn in_cluster_config_requires_service_host_and_token() -> Result<(), String> {
    let missing = K8sApiClient::in_cluster_from(None, None, Path::new("/nonexistent"));
    assert!(missing.err().unwrap_or_default().contains("FDAI_AGENT_KUBECTL_BIN"));
    let no_token = K8sApiClient::in_cluster_from(Some("10.0.0.1"), Some("443"), Path::new("/nonexistent"));
    assert!(no_token.err().unwrap_or_default().contains("token"));
    assert!(K8sApiClient::in_cluster_from(Some("10.0.0.1"), Some("x"), Path::new("/")).is_err());
    assert!(K8sApiClient::in_cluster_from(Some("evil/host"), None, Path::new("/")).is_err());
    let dir = std::env::temp_dir().join(format!("fdai-k8s-sa-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("token"), "tok").map_err(|e| e.to_string())?;
    std::fs::write(dir.join("ca.crt"), "not a pem").map_err(|e| e.to_string())?;
    let bad_ca = K8sApiClient::in_cluster_from(Some("10.0.0.1"), None, &dir);
    assert!(bad_ca.err().unwrap_or_default().contains("no certificates"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(K8sApiClient::with_base_url("http://10.0.0.1:8001", None).is_err(), "plain http only on loopback");
    Ok(())
}

#[tokio::test]
async fn snapshot_dry_run_apply_observe_and_rollback_round_trip() -> Result<(), String> {
    let (api, exec, srv) = start_mock().await?;
    let comps = vec![String::from("console-v1"), String::from("operator-service")];
    let snap = exec.snapshot_current_images("fdai", &comps).await?;
    assert_eq!(snap["console-v1"], format!("acr.io/fdai-console-v1@sha256:{}", "a".repeat(64)));

    let target = BTreeMap::from([
        (String::from("console-v1"), format!("sha256:{}", "b".repeat(64))),
        (String::from("operator-service"), format!("sha256:{}", "c".repeat(64))),
    ]);
    exec.dry_run_upgrade("fdai", "acr.io", &target).await?;
    let dry: Vec<Recorded> = requests(&api).into_iter().filter(|r| r.method == "PATCH").collect();
    assert_eq!(dry.len(), 2);
    for r in &dry {
        assert!(r.path_and_query.contains("dryRun=All"), "{}", r.path_and_query);
        assert!(r.path_and_query.contains("fieldManager=fdai-lifecycle-agent"));
        assert_eq!(r.content_type, "application/strategic-merge-patch+json");
        assert_eq!(r.authorization, "Bearer test-token");
    }
    assert_eq!(dry[1].body["spec"]["template"]["spec"]["containers"][0]["name"], "operator");
    // Dry-run never mutates.
    assert_eq!(exec.snapshot_current_images("fdai", &comps).await?, snap);

    exec.apply_upgrade("fdai", "acr.io", &target, 30).await?;
    let obs = exec.observe_health("fdai", &target, 5).await?;
    assert!(obs.healthy, "{}", obs.summary);
    assert_eq!(obs.observed_images["console-v1"], format!("acr.io/fdai-console-v1@sha256:{}", "b".repeat(64)));

    let rb = exec.rollback("fdai", &snap, 5).await?;
    assert!(rb.healthy, "{}", rb.summary);
    assert_eq!(exec.snapshot_current_images("fdai", &comps).await?, snap);
    srv.abort();
    Ok(())
}

#[tokio::test]
async fn rollout_wait_times_out_and_missing_container_fails_closed() -> Result<(), String> {
    let (api, exec, srv) = start_mock().await?;
    if let Ok(mut s) = api.stuck.lock() {
        *s = true;
    }
    let target = BTreeMap::from([(String::from("console-v1"), format!("sha256:{}", "d".repeat(64)))]);
    exec.apply_upgrade("fdai", "acr.io", &target, 30).await?;
    let started = Instant::now();
    let err = exec.wait_for_rollout("fdai", "fdai-console-v1", 1).await.err().unwrap_or_default();
    assert!(err.contains("did not converge"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(5));
    let obs = exec.observe_health("fdai", &target, 1).await?;
    assert!(!obs.healthy);

    if let Ok(mut d) = api.deployments.lock() {
        d.insert("fdai-console-v1".into(), deployment("fdai-console-v1", "sidecar", "x"));
    }
    let err = exec.apply_upgrade("fdai", "acr.io", &target, 30).await.err().unwrap_or_default();
    assert!(err.contains("no container named 'console-v1'"), "{err}");
    let missing = exec.snapshot_current_images("fdai", &[String::from("isolated-executor")]).await;
    assert!(missing.err().unwrap_or_default().contains("HTTP 404"));
    srv.abort();
    Ok(())
}

#[tokio::test]
async fn stencil_env_carrier_and_topology_use_native_api() -> Result<(), String> {
    let (api, exec, srv) = start_mock().await?;
    let before = exec.snapshot_current_stencil_env("fdai").await?;
    assert_eq!(before.get("FDAI_STENCIL_EDITION").map(String::as_str), Some("lite-observe-alert"));
    assert!(!before.contains_key("UNRELATED"));

    let target = BTreeMap::from([
        (String::from("FDAI_STENCIL_EDITION"), String::from("standard-sre")),
        (String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1")),
    ]);
    let carrier = json!({"carrier_b64": "Y2Fycmllcg=="});
    exec.apply_stencil_env("fdai", &target, Some(&carrier), 5).await?;
    let reqs = requests(&api);
    let secret = reqs.iter().find(|r| r.path_and_query.contains("/secrets/")).ok_or("no secret apply")?;
    assert_eq!(secret.content_type, "application/apply-patch+yaml");
    assert!(secret.path_and_query.contains("force=true"));
    assert_eq!(secret.body["stringData"]["FDAI_RUNTIME_ENTITLEMENT_CARRIER"], "Y2Fycmllcg==");
    let core_patch = reqs
        .iter()
        .find(|r| r.method == "PATCH" && r.path_and_query.contains("fdai-core-control-plane"))
        .ok_or("no core patch")?;
    let env0 = &core_patch.body["spec"]["template"]["spec"]["containers"][0]["env"][0];
    assert_eq!(env0["valueFrom"]["secretKeyRef"]["name"], "fdai-staged-entitlement");

    let obs = exec.observe_stencil_env("fdai", "standard-sre", &target, 5).await?;
    assert!(obs.healthy, "{}", obs.summary);
    let rb = exec.rollback_stencil_env("fdai", &before, 5).await?;
    assert!(rb.healthy);
    let after = exec.snapshot_current_stencil_env("fdai").await?;
    assert_eq!(after, before, "rollback restores and removes added keys");

    let topo = exec.observe_runtime_topology("fdai").await?;
    assert!(topo.observed_workloads.contains(&String::from("console-v1")));
    assert_eq!(topo.database_mode.as_deref(), Some("managed"));
    assert_eq!(topo.current_edition.as_deref(), Some("lite-observe-alert"));
    srv.abort();
    Ok(())
}

#[tokio::test]
async fn unauthorized_status_message_is_surfaced() -> Result<(), String> {
    let (_api, exec, srv) = start_mock().await?;
    let port = exec.client.base_url.rsplit(':').next().unwrap_or("0").to_string();
    let anon = K8sApiExecutor::new(K8sApiClient::with_base_url(&format!("http://127.0.0.1:{port}"), None)?, None);
    let err = anon.get_deployment("fdai", "fdai-console-v1").await.err().unwrap_or_default();
    assert!(err.contains("HTTP 401") && err.contains("Unauthorized"), "{err}");
    srv.abort();
    Ok(())
}
