// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::{build_bootstrap_routes_with_defaults, new_bootstrap_session, BootstrapDefaults};
use super::*;
use fdai_http_runtime::axum::body::{to_bytes, Body};
use fdai_http_runtime::axum::http::Request;
use fdai_http_runtime::HubRemotePolicy;
use std::path::Path;

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("fdai-hub-names-{}", super::super::generate_hex_random(8)));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A Hub process: its router and one request helper.
struct TestHub {
    port: u16,
    server: tokio::task::JoinHandle<()>,
}

impl TestHub {
    async fn start(dir: &Path, defaults: BootstrapDefaults) -> Self {
        let hub = LifecycleHubState::open_with_config(
            Some(dir.join("lifecycle-hub-state.json")),
            Some(dir.join("lifecycle-hub-ed25519.pkcs8")),
            String::from("http://127.0.0.1:8022"),
            String::from("test"),
            None,
            HubRemotePolicy::from_env("hub"),
        );
        let app = build_bootstrap_routes_with_defaults(Arc::clone(&hub), defaults).with_state(hub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        Self { port, server }
    }

    async fn send(&self, method: &str, path: &str, csrf: &str, body: Value) -> (StatusCode, Value) {
        use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
        let origin = format!("http://127.0.0.1:{}", self.port);
        let request = Request::builder()
            .method(method)
            .uri(format!("{origin}{path}"))
            .header("host", format!("127.0.0.1:{}", self.port))
            .header("origin", &origin)
            .header("content-type", "application/json")
            .header("x-fdai-csrf", csrf)
            .body(if method == "GET" { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        let client: Client<_, Body> = Client::builder(TokioExecutor::new()).build_http();
        let response = client.request(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(Body::new(response.into_body()), 4 * 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn profile(&self) -> Value {
        self.send("GET", "/setup/api/status", "", Value::Null).await.1["guided_profile"].clone()
    }

    async fn action(&self, action: &str, payload: Value) -> Value {
        let status = self.send("GET", "/setup/api/status", "", Value::Null).await.1;
        let csrf = status["csrf_token"].as_str().unwrap().to_string();
        let (code, body) = self.send("POST", "/setup/api/actions", &csrf, json!({"action": action, "payload": payload})).await;
        assert_eq!(code, StatusCode::OK, "{action}: {body}");
        body["guided_profile"].clone()
    }
}

impl Drop for TestHub {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn plan() -> Value {
    json!({
        "runtime_platform": "container-apps",
        "database_placement": "postgres-aca",
        "region": "japaneast",
        "resource_group": "rg-acme-shared",
        "vnet_name": "vnet-acme-shared",
        "naming": {
            "mode": "custom", "org_code": "acme", "system_code": "ops", "env_code": "stg",
            "type_codes": {"subnet": "sbn"}, "overrides": {"key_vault": "acme-ops-kv-one"},
        },
    })
}

#[tokio::test]
async fn names_and_region_of_a_plan_return_after_the_hub_is_installed_again() {
    let dir = TempDir::new();
    {
        let hub = TestHub::start(&dir.0, BootstrapDefaults::public_network()).await;
        assert_eq!(hub.profile().await["names_restored"], false);
        let planned = hub.action("install", plan()).await;
        assert_eq!(planned["names_restored"], false);
    }
    // The state and the key of the Hub are gone, as after a cleanup. The names stay.
    for name in ["lifecycle-hub-state.json", "lifecycle-hub-ed25519.pkcs8", "bootstrap-checkpoint.json"] {
        let _ = std::fs::remove_file(dir.0.join(name));
    }
    let saved = std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
    assert!(!saved.contains("subscription") && !saved.contains("tenant"), "{saved}");

    let hub = TestHub::start(&dir.0, BootstrapDefaults::public_network()).await;
    let profile = hub.profile().await;
    assert_eq!(profile["names_restored"], true);
    assert_eq!(profile["region"], "japaneast");
    assert_eq!(profile["resource_group"], "rg-acme-shared");
    assert_eq!(profile["resource_group_generated"], false);
    assert_eq!(profile["vnet_name"], "vnet-acme-shared");
    for (key, value) in [("org_code", "acme"), ("system_code", "ops"), ("env_code", "stg")] {
        assert_eq!(profile["naming"][key], value);
    }
    assert_eq!(profile["naming"]["type_codes"]["subnet"], "sbn");
    assert_eq!(profile["naming"]["overrides"]["key_vault"], "acme-ops-kv-one");

    // A reset of an unfinished setup keeps them too.
    let reset = hub.action("reset", json!({"clear_target": true})).await;
    assert_eq!((&reset["names_restored"], &reset["resource_group"]), (&json!(true), &json!("rg-acme-shared")));

    // "Use the defaults" forgets them for good.
    let defaults = hub.action("forget_names", json!({})).await;
    assert_eq!(defaults["names_restored"], false);
    assert_eq!(defaults["region"], "koreacentral");
    assert_eq!(defaults["resource_group_mode"], "auto");
    assert_eq!(defaults["naming"]["org_code"], "");
    assert!(!dir.0.join(FILE_NAME).exists());
    drop(hub);
    let hub = TestHub::start(&dir.0, BootstrapDefaults::public_network()).await;
    assert_eq!(hub.profile().await["names_restored"], false);
}

#[tokio::test]
async fn forgetting_removes_the_names_of_fdai_while_the_hub_target_is_selected() {
    let dir = TempDir::new();
    let hub = TestHub::start(&dir.0, BootstrapDefaults::public_network()).await;
    hub.action("configure", plan()).await;
    let selected = hub.action("configure", json!({"install_target": "lifecycle-hub", "resource_group": "rg-ops-hub"})).await;
    assert_eq!(selected["other_target_names"]["resource_group"], "rg-acme-shared");
    let after = hub.action("forget_names", json!({})).await;
    assert_eq!((&after["install_target"], &after["resource_group"]), (&json!("lifecycle-hub"), &json!("rg-ops-hub")));
    let fdai = &after["other_target_names"];
    assert!(fdai["resource_group"].is_null() && fdai["vnet_name"].is_null() && fdai["naming"]["org_code"] == "", "{fdai}");
    assert!(!dir.0.join(FILE_NAME).exists());
}

#[tokio::test]
async fn a_plan_with_default_names_forgets_the_earlier_ones() {
    let dir = TempDir::new();
    let hub = TestHub::start(&dir.0, BootstrapDefaults::public_network()).await;
    hub.action("configure", plan()).await;
    assert!(dir.0.join(FILE_NAME).exists());
    hub.action("configure", json!({"network_access_mode": "public"})).await;
    assert!(dir.0.join(FILE_NAME).exists(), "a change of another setting keeps the names");
    hub.action("install", json!({
        "region": "koreacentral", "resource_group": "", "vnet_name": "", "naming": {"mode": "caf", "system_code": "fdai"},
    }))
    .await;
    assert!(!dir.0.join(FILE_NAME).exists());
}

fn session_with(dir: &Path, file: &str, defaults: BootstrapDefaults) -> BootstrapSessionState {
    let path = dir.join(FILE_NAME);
    std::fs::write(&path, file).unwrap();
    let mut s = new_bootstrap_session(defaults);
    s.saved_names = SavedNames { path: Some(path), start_region: s.region.clone(), restored: false };
    s
}

#[test]
fn values_from_the_start_command_win_over_saved_names() {
    let dir = TempDir::new();
    let file = json!({
        "region": "japaneast", "resource_group": "rg-old", "vnet_name": "vnet-old",
        "naming": {"org_code": "acme", "overrides": {"resource_group": "rg-old", "acr": "acmecr1"}},
    })
    .to_string();
    let mut defaults = BootstrapDefaults::public_network();
    defaults.region = String::from("westus3");
    defaults.resource_group = Some(String::from("rg-start"));
    let mut s = session_with(&dir.0, &file, defaults);
    restore(&mut s, true);
    assert_eq!((s.region.as_str(), s.resource_group.as_deref()), ("westus3", Some("rg-start")));
    assert!(!s.naming.overrides.contains_key("resource_group"));
    assert_eq!(s.naming.org_code, "acme");

    // A new installation after a finished one keeps the rules only.
    let mut s = session_with(&dir.0, &file, BootstrapDefaults::public_network());
    restore(&mut s, false);
    assert_eq!((s.region.as_str(), s.naming.org_code.as_str()), ("japaneast", "acme"));
    assert!(s.resource_group.is_none() && s.vnet_name.is_none() && s.naming.overrides.is_empty());
}

#[test]
fn a_damaged_or_unsafe_file_never_stops_setup() {
    let dir = TempDir::new();
    for file in ["", "not json", "[]", &"x".repeat(70_000)] {
        let mut s = session_with(&dir.0, file, BootstrapDefaults::public_network());
        restore(&mut s, true);
        assert!(!s.saved_names.restored && is_default(&s), "{:.20}", file);
    }
    let bad = json!({"region": "$(id)", "resource_group": "a b;c", "vnet_name": "../x", "naming": {"org_code": "A;rm"}}).to_string();
    let mut s = session_with(&dir.0, &bad, BootstrapDefaults::public_network());
    restore(&mut s, true);
    assert!(!s.saved_names.restored && is_default(&s));
}
