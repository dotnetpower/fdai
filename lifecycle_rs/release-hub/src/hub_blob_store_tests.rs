// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_state::{CatalogEvent, PersistedReleaseHubData, ReleaseHubState, StoredRelease};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{Path as AxPath, State};
use fdai_http_runtime::axum::http::HeaderMap;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::Router;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};

struct MockBlobServerState {
    blobs: RwLock<BTreeMap<String, (Vec<u8>, String)>>,
    seq: AtomicU64,
    get_status: AtomicU16,
    put_status: AtomicU16,
    puts: AtomicU64,
}

async fn mock_get_or_head(
    State(st): State<Arc<MockBlobServerState>>,
    AxPath((container, key)): AxPath<(String, String)>,
    method: Method,
) -> Response {
    let status = st.get_status.load(Ordering::SeqCst);
    if status != 200 {
        return Response::builder()
            .status(status)
            .body(Body::empty())
            .unwrap();
    }
    let entry = st
        .blobs
        .read()
        .unwrap()
        .get(&format!("{container}/{key}"))
        .cloned();
    let Some((bytes, etag)) = entry else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap();
    };
    Response::builder()
        .status(StatusCode::OK)
        .header("etag", etag)
        .header("content-length", bytes.len())
        .body(Body::from(if method == Method::HEAD {
            Vec::new()
        } else {
            bytes
        }))
        .unwrap()
}

async fn mock_put(
    State(st): State<Arc<MockBlobServerState>>,
    AxPath((container, key)): AxPath<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    st.puts.fetch_add(1, Ordering::SeqCst);
    let status = st.put_status.load(Ordering::SeqCst);
    if status != 201 {
        return Response::builder()
            .status(status)
            .body(Body::empty())
            .unwrap();
    }
    let full = format!("{container}/{key}");
    let mut map = st.blobs.write().unwrap();
    let current_etag = map.get(&full).map(|(_, etag)| etag.as_str());
    if headers.get("if-match").and_then(|v| v.to_str().ok()) != current_etag
        || current_etag.is_none()
    {
        return Response::builder()
            .status(StatusCode::PRECONDITION_FAILED)
            .body(Body::empty())
            .unwrap();
    }
    let next = st.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let etag = format!("\"saved-{next}\"");
    map.insert(full, (body.to_vec(), etag.clone()));
    Response::builder()
        .status(StatusCode::CREATED)
        .header("etag", etag)
        .body(Body::empty())
        .unwrap()
}

struct Fixture {
    state: Arc<MockBlobServerState>,
    store: HubBlobStore,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    async fn new() -> Self {
        let state = Arc::new(MockBlobServerState {
            blobs: RwLock::new(BTreeMap::new()),
            seq: AtomicU64::new(0),
            get_status: AtomicU16::new(200),
            put_status: AtomicU16::new(201),
            puts: AtomicU64::new(0),
        });
        let app = Router::new()
            .route(
                "/{container}/{*key}",
                get(mock_get_or_head).head(mock_get_or_head).put(mock_put),
            )
            .with_state(Arc::clone(&state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            fdai_http_runtime::axum::serve(listener, app).await.unwrap();
        });
        let store = HubBlobStore::new(
            &format!("http://127.0.0.1:{port}/release-hub"),
            "state/state.json",
            true,
        )
        .unwrap();
        Self {
            state,
            store,
            server,
        }
    }

    fn seed(&self, bytes: Vec<u8>, etag: &str) {
        self.state.blobs.write().unwrap().insert(
            String::from("release-hub/state/state.json"),
            (bytes, String::from(etag)),
        );
    }

    fn stored(&self) -> Vec<u8> {
        self.state.blobs.read().unwrap()["release-hub/state/state.json"]
            .0
            .clone()
    }

    fn hub(&self) -> Arc<ReleaseHubState> {
        ReleaseHubState::open_with_storage(
            Some("must-not-use-local-state.json".into()),
            None,
            None,
            Ok(Some(self.store.clone())),
            fdai_http_runtime::HubRemotePolicy::from_env("release-hub"),
        )
    }
}

fn catalog() -> Value {
    let mut data = PersistedReleaseHubData::fresh();
    data.revision = 17;
    data.last_updated_unix = 1;
    data.releases.insert(
        String::from("fixture-release"),
        StoredRelease {
            id: String::from("fixture-release"),
            label: String::from("Fixture release"),
            manifest: String::from("{}"),
            digest: String::from("fixture-digest"),
            signature: None,
            published_at: None,
            recalled_at: None,
            capability_ids: Vec::new(),
            stencil_id: None,
        },
    );
    data.events.push(CatalogEvent {
        revision: 17,
        release_id: String::from("fixture-release"),
        action: String::from("register"),
        reason: String::from("Fixture"),
        channel: None,
        occurred_at: data.created_at.clone(),
        actor: String::from("fixture"),
    });
    let mut document = serde_json::to_value(data).unwrap();
    document["trust_root_version"] = json!(3);
    document["trust_keys"] = json!([{"key_id": "retained-key"}]);
    document["saved_stencils"] = json!({"retained": {"title": "Retained profile"}});
    document["events"][0]["event_hash"] = json!("retained-event-hash");
    document
}

async fn request(
    port: u16,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let req = Request::builder()
        .method(method)
        .uri(format!("http://127.0.0.1:{port}{path}"))
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(
            body.map(|b| b.to_string()).unwrap_or_default(),
        )))
        .unwrap();
    let response = client.request(req).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn serve(hub: Arc<ReleaseHubState>) -> (u16, tokio::task::JoinHandle<()>) {
    let app = crate::hub_routes::build_release_hub_router_with_state(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        fdai_http_runtime::axum::serve(listener, app).await.unwrap();
    });
    (port, server)
}

#[test]
fn blob_environment_preserves_existing_default_signer() {
    const CHILD: &str = "FDAI_BLOB_SELECTION_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let key_path = std::path::PathBuf::from(".fdai/release-hub-ed25519.pkcs8");
        let existing = ReleaseHubState::open_with_paths(None, Some(key_path.clone()));
        assert!(!existing.public_key_bytes.is_empty());
        let key_bytes = std::fs::read(&key_path).unwrap();
        let hub = ReleaseHubState::open_from_env();
        assert_eq!(hub.storage_backend(), "blob");
        assert!(hub.state_path.is_none());
        assert!(hub.pg_ledger.is_none());
        assert!(matches!(&hub.blob_store, Ok(Some(_))));
        assert!(hub.require_hydrated().is_err());
        assert!(hub.persist(&PersistedReleaseHubData::fresh()).is_err());
        assert_eq!(hub.public_key_bytes, existing.public_key_bytes);
        assert_eq!(
            ReleaseHubState::open_from_env().public_key_bytes,
            existing.public_key_bytes
        );
        assert_eq!(std::fs::read(&key_path).unwrap(), key_bytes);
        return;
    }
    let fixture_dir = std::env::current_dir().unwrap().join(format!(
        ".fdai/test-fixtures/blob-default-signer-{}",
        std::process::id(),
    ));
    std::fs::create_dir_all(&fixture_dir).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "hub_blob_store::tests::blob_environment_preserves_existing_default_signer",
        ])
        .current_dir(&fixture_dir)
        .env(CHILD, "1")
        .env(
            "FDAI_RELEASE_HUB_BLOB_CONTAINER_URL",
            "https://example.com/container",
        )
        .env(
            "FDAI_RELEASE_HUB_STATE_PATH",
            "must-not-use-local-state.json",
        )
        .env_remove("FDAI_RELEASE_HUB_BLOB_STATE_NAME")
        .env_remove("FDAI_RELEASE_HUB_KEY_FILE")
        .env_remove("FDAI_RELEASE_HUB_KEY_PATH")
        .env_remove("FDAI_HUB_DEVELOPMENT_SIGNING_KEY")
        .env_remove("FDAI_RELEASE_HUB_SIGNING_KEY")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&fixture_dir).unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn invalid_database_address_stops_startup_unless_blob_is_configured() {
    const CHILD: &str = "FDAI_DATABASE_ADDRESS_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        println!("backend={}", ReleaseHubState::open_from_env().storage_backend());
        return;
    }
    let fixture_dir = std::env::current_dir().unwrap().join(format!(
        ".fdai/test-fixtures/database-address-{}",
        std::process::id(),
    ));
    std::fs::create_dir_all(&fixture_dir).unwrap();
    let open = |settings: &[(&str, &str)]| {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "--nocapture",
                "hub_blob_store::tests::invalid_database_address_stops_startup_unless_blob_is_configured",
            ])
            .current_dir(&fixture_dir)
            .env(CHILD, "1");
        for name in [
            "FDAI_RELEASE_HUB_BLOB_CONTAINER_URL",
            "FDAI_RELEASE_HUB_BLOB_STATE_NAME",
            "FDAI_RELEASE_HUB_DATABASE_URL",
            "FDAI_RELEASE_HUB_STATE_PATH",
            "FDAI_HUB_DATABASE_URL",
        ] {
            command.env_remove(name);
        }
        let result = command.envs(settings.iter().copied()).output().unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        (result.status.success(), text)
    };
    let sqlite = ("FDAI_RELEASE_HUB_DATABASE_URL", "sqlite:////data/hub.sqlite");
    let rejected = open(&[sqlite]);
    let with_blob = open(&[
        sqlite,
        ("FDAI_RELEASE_HUB_BLOB_CONTAINER_URL", "https://example.com/container"),
    ]);
    let file = open(&[("FDAI_RELEASE_HUB_STATE_PATH", "state.json")]);
    std::fs::remove_dir_all(&fixture_dir).unwrap();
    assert!(!rejected.0, "{}", rejected.1);
    assert!(
        rejected.1.contains("FDAI_RELEASE_HUB_DATABASE_URL is invalid"),
        "{}",
        rejected.1
    );
    assert!(with_blob.0 && with_blob.1.contains("backend=blob"), "{}", with_blob.1);
    assert!(file.0 && file.1.contains("backend=file"), "{}", file.1);
}

#[test]
fn configured_blob_never_selects_file_on_invalid_settings() {
    assert!(matches!(
        HubBlobStore::from_settings(None, None, false),
        Ok(None)
    ));
    for url in [
        "",
        " ",
        "http://example.com/container",
        "https://example.com/container?sig=redacted",
        "https://example.com/../container",
        "https://example.com/container#fragment",
    ] {
        let config = HubBlobStore::from_settings(Some(url), None, false);
        assert!(config.is_err());
        let hub = ReleaseHubState::open_with_storage(
            Some("must-not-read.json".into()),
            None,
            None,
            config,
            fdai_http_runtime::HubRemotePolicy::from_env("release-hub"),
        );
        assert_eq!(hub.storage_backend(), "blob");
        assert!(hub.state_path.is_none());
        assert!(hub.require_hydrated().is_err());
        assert!(hub.persist(&PersistedReleaseHubData::fresh()).is_err());
        assert!(!hub.renew_if_due());
    }
    assert!(HubBlobStore::from_settings(
        Some("https://example.com/container"),
        Some("../state"),
        false
    )
    .is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hydration_gates_serving_and_conditional_writes_preserve_deployed_fields() {
    let fixture = Fixture::new().await;
    let original = catalog();
    fixture.seed(serde_json::to_vec(&original).unwrap(), "\"initial\"");
    let hub = fixture.hub();
    assert!(hub.state_path.is_none());
    let (port, server) = serve(Arc::clone(&hub)).await;
    for path in [
        "/readyz",
        "/v1/catalog",
        "/v1/catalog/export",
        "/v1/catalog/metadata",
        "/v1/stencil-grants/example",
        "/v1/deployment-requests",
    ] {
        assert_eq!(
            request(port, Method::GET, path, None).await.0,
            StatusCode::SERVICE_UNAVAILABLE,
            "{path}"
        );
    }
    assert_eq!(
        request(port, Method::HEAD, "/readyz", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        request(port, Method::GET, "/healthz", None).await.0,
        StatusCode::OK
    );
    assert!(!hub.renew_if_due());
    assert!(hub.persist(&hub.data.read().unwrap()).is_err());
    assert_eq!(fixture.state.puts.load(Ordering::SeqCst), 0);

    hub.hydrate_from_blob_if_configured().await.unwrap();
    let (status, ready) = request(port, Method::GET, "/readyz", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ready["storage_backend"], "blob");
    let (status, snapshot) = request(port, Method::GET, "/v1/catalog", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snapshot["revision"], 17);
    assert_eq!(snapshot["releases"].as_array().unwrap().len(), 1);
    let (status, _) = request(
        port,
        Method::POST,
        "/v1/catalog/renew",
        Some(json!({
            "revision": 17, "confirmation": "renew 17", "reason": "Fixture renewal",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let saved: Value = serde_json::from_slice(&fixture.stored()).unwrap();
    assert_eq!(saved["revision"], 18);
    for field in ["trust_root_version", "trust_keys", "saved_stencils"] {
        assert_eq!(saved[field], original[field]);
    }
    assert_eq!(saved["events"][0], original["events"][0]);
    assert_eq!(saved["events"].as_array().unwrap().len(), 2);
    assert_eq!(fixture.state.puts.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blob_load_failures_do_not_fall_back_create_or_renew() {
    let fixture = Fixture::new().await;
    for (status, body, etag) in [
        (404, Vec::new(), "\"missing\""),
        (503, Vec::new(), "\"unavailable\""),
        (200, b"not-json".to_vec(), "\"invalid\""),
        (200, b"{}".to_vec(), "\"incomplete\""),
        (
            200,
            serde_json::to_vec(&PersistedReleaseHubData::fresh()).unwrap(),
            "\"empty\"",
        ),
        (200, serde_json::to_vec(&catalog()).unwrap(), ""),
    ] {
        fixture.state.get_status.store(status, Ordering::SeqCst);
        fixture.seed(body.clone(), etag);
        let hub = fixture.hub();
        let (port, server) = serve(Arc::clone(&hub)).await;
        assert!(hub.hydrate_from_blob_if_configured().await.is_err());
        assert_eq!(
            request(port, Method::GET, "/readyz", None).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            request(port, Method::GET, "/v1/catalog", None).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(!hub.renew_if_due());
        assert!(hub.persist(&PersistedReleaseHubData::fresh()).is_err());
        assert_eq!(fixture.stored(), body);
        server.abort();
    }
    assert_eq!(fixture.state.puts.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_or_conflicting_blob_write_preserves_source_and_blocks_further_writes() {
    for (conflict, oci_put) in [(true, false), (false, false), (true, true), (false, true)] {
        let fixture = Fixture::new().await;
        fixture.seed(serde_json::to_vec(&catalog()).unwrap(), "\"initial\"");
        let hub = fixture.hub();
        hub.hydrate_from_blob_if_configured().await.unwrap();
        if conflict {
            let mut remote = catalog();
            remote["revision"] = json!(19);
            fixture.seed(serde_json::to_vec(&remote).unwrap(), "\"other-replica\"");
        } else {
            fixture.state.put_status.store(503, Ordering::SeqCst);
        }
        let before = fixture.stored();
        let (port, server) = serve(Arc::clone(&hub)).await;
        let (method, path, body) = if oci_put {
            (
                Method::PUT,
                "/v2/fdai/core/manifests/0.1.0",
                json!({"schemaVersion": 2}),
            )
        } else {
            (
                Method::POST,
                "/v1/catalog/renew",
                json!({
                    "revision": 17, "confirmation": "renew 17", "reason": "Fixture renewal",
                }),
            )
        };
        let (status, _) = request(port, method, path, Some(body)).await;
        assert_eq!(
            status,
            if conflict {
                StatusCode::CONFLICT
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            }
        );
        assert_eq!(fixture.stored(), before);
        assert_eq!(
            request(port, Method::GET, "/v1/catalog", None).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            request(port, Method::GET, "/readyz", None).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(!hub.renew_if_due());
        assert!(hub.persist(&PersistedReleaseHubData::fresh()).is_err());
        assert_eq!(fixture.state.puts.load(Ordering::SeqCst), 1);
        server.abort();
    }
}
