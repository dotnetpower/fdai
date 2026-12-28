use super::*;
use crate::hub_state::StoredRelease;
use fdai_http_runtime::axum::body::{Body, Bytes};
use fdai_http_runtime::axum::extract::Path as RoutePath;
use fdai_http_runtime::axum::http::{HeaderMap, Method, Request as HttpRequest};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;

const SUBSCRIPTION: &str = "11111111-2222-3333-4444-555555555555";
const OTHER: &str = "99999999-2222-3333-4444-555555555555";

fn body(key: char, version: &str) -> Value {
    json!({
        "installation_key": key.to_string().repeat(64), "subscription_id": SUBSCRIPTION,
        "release_version": version, "region": "koreacentral", "operation": "install",
    })
}

fn fields(value: Value) -> serde_json::Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn publish(hub: &ReleaseHubState, version: &str, published: bool) {
    hub.data.write().unwrap().releases.insert(
        String::from(version),
        StoredRelease {
            id: String::from(version),
            label: String::from(version),
            manifest: String::from("{}"),
            digest: String::from("fixture"),
            signature: None,
            published_at: published.then(|| String::from("2026-12-01T00:00:00Z")),
            recalled_at: None,
            capability_ids: Vec::new(),
            stencil_id: None,
        },
    );
}

fn reports() -> InstallationReports {
    let hub = ReleaseHubState::open_ephemeral();
    publish(&hub, "0.6.100", true);
    publish(&hub, "0.6.101", true);
    publish(&hub, "0.6.102", false);
    InstallationReports::new(hub)
}

#[tokio::test]
async fn an_update_moves_the_version_and_keeps_the_first_report() {
    let reports = reports();
    let first = reports.record(&fields(body('a', "0.6.100"))).await.unwrap();
    reports.record(&fields(body('b', "0.6.100"))).await.unwrap();
    let mut update = body('a', "0.6.101");
    update["operation"] = json!("update");
    reports.record(&fields(update)).await.unwrap();

    let (rows, total) = reports.list(0).await.unwrap();
    assert_eq!((rows.len(), total), (2, 2), "one row for each installation");
    let row = rows.iter().find(|row| row.installation_key.starts_with('a')).unwrap();
    assert_eq!((row.release_version.as_str(), row.operation.as_str()), ("0.6.101", "update"));
    assert_eq!(row.first_reported_at, first.first_reported_at);
}

#[tokio::test]
async fn refuses_malformed_unknown_and_foreign_reports() {
    let reports = reports();
    for (field, value) in [
        ("installation_key", json!("abc")),
        ("subscription_id", json!("00000000-0000-0000-0000-000000000000")),
        ("release_version", json!("latest")),
        ("region", json!("Korea Central")),
        ("operation", json!("delete")),
        ("region", Value::Null),
    ] {
        let mut broken = body('a', "0.6.100");
        broken[field] = value;
        assert_eq!(reports.record(&fields(broken)).await.unwrap_err().status, 422, "{field}");
    }
    let mut extra = body('a', "0.6.100");
    extra["resource_group"] = json!("rg-private-name");
    assert_eq!(reports.record(&fields(extra)).await.unwrap_err().status, 422);
    for version in ["0.6.102", "9.9.9"] {
        assert_eq!(reports.record(&fields(body('a', version))).await.unwrap_err().status, 409, "{version}");
    }
    assert_eq!(reports.list(0).await.unwrap().1, 0, "nothing was stored");

    reports.record(&fields(body('a', "0.6.100"))).await.unwrap();
    let mut foreign = body('a', "0.6.101");
    foreign["subscription_id"] = json!(OTHER);
    assert_eq!(reports.record(&fields(foreign)).await.unwrap_err().status, 409);
    assert_eq!(reports.list(0).await.unwrap().0[0].subscription_id, SUBSCRIPTION);
}

#[tokio::test]
async fn limits_reports_per_minute() {
    let reports = reports();
    {
        // Fill the current and the next minute, so a clock tick can't empty the window.
        let mut shared = reports.shared.lock().await;
        shared.window_minute = now_unix_secs() / 60;
        shared.window_reports = MAX_REPORTS_PER_MINUTE;
    }
    let minute = now_unix_secs() / 60;
    let refused = reports.record(&fields(body('a', "0.6.100"))).await;
    if now_unix_secs() / 60 == minute {
        assert_eq!(refused.unwrap_err().status, 429);
    }
}

#[test]
fn a_full_list_still_accepts_known_installations_and_pages_by_latest_report() {
    let mut document = Document::default();
    for index in 0..MAX_INSTALLATIONS {
        let key = format!("{index:064x}");
        document.installations.insert(
            key.clone(),
            InstallationReport {
                installation_key: key,
                subscription_id: String::from(SUBSCRIPTION),
                release_version: String::from("0.6.100"),
                region: String::from("koreacentral"),
                operation: String::from("install"),
                first_reported_at: format_unix_rfc3339(1_700_000_000 + index as u64),
                last_reported_at: format_unix_rfc3339(1_700_000_000 + index as u64),
            },
        );
    }
    let new = parse(&fields(body('f', "0.6.100")), "2026-12-28T00:00:00Z").unwrap();
    assert_eq!(apply(&mut document, new.clone()).unwrap_err().status, 503);
    let known = InstallationReport { installation_key: format!("{:064x}", 5), ..new };
    apply(&mut document, known.clone()).unwrap();

    let (rows, total) = page(document, 0);
    assert_eq!((rows.len(), total), (PAGE_SIZE, MAX_INSTALLATIONS));
    assert_eq!(rows[0].installation_key, known.installation_key);
    assert!(rows.windows(2).all(|pair| pair[0].last_reported_at >= pair[1].last_reported_at));
}

#[tokio::test]
async fn a_state_file_hub_keeps_reports_in_a_separate_private_file() {
    let directory = std::env::temp_dir().join(format!("fdai-installation-reports-{}", std::process::id()));
    let state = directory.join("release-hub.json");
    std::fs::create_dir_all(&directory).unwrap();
    let hub = ReleaseHubState::open_with_paths(Some(state.clone()), Some(directory.join("key.pkcs8")));
    publish(&hub, "0.6.100", true);
    InstallationReports::new(Arc::clone(&hub)).record(&fields(body('a', "0.6.100"))).await.unwrap();
    // A restarted Hub reads them again.
    assert_eq!(InstallationReports::new(hub).list(0).await.unwrap().1, 1);
    let file = directory.join(FILE_NAME);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    if let Ok(catalog) = std::fs::read_to_string(&state) {
        assert!(!catalog.contains(SUBSCRIPTION), "the catalog never carries a subscription");
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Blob storage that behaves like Azure for conditional writes.
#[derive(Default)]
struct Blobs {
    documents: std::sync::Mutex<BTreeMap<String, (Vec<u8>, u64)>>,
    /// Another replica saves this right before the next write.
    interfere: std::sync::Mutex<Option<Vec<u8>>>,
}

async fn blob_api(
    State(blobs): State<Arc<Blobs>>,
    RoutePath(name): RoutePath<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut documents = blobs.documents.lock().unwrap();
    let answer = |status: u16, etag: u64, body: Vec<u8>| {
        Response::builder().status(status).header("etag", format!("\"{etag}\"")).body(Body::from(body)).unwrap()
    };
    if method == Method::GET {
        return documents.get(&name).map_or_else(
            || answer(404, 0, Vec::new()),
            |(bytes, etag)| answer(200, *etag, bytes.clone()),
        );
    }
    if let Some(other) = blobs.interfere.lock().unwrap().take() {
        let etag = documents.get(&name).map_or(100, |(_, etag)| etag + 100);
        documents.insert(name.clone(), (other, etag));
    }
    let current = documents.get(&name).map(|(_, etag)| *etag);
    let header = |key: &str| headers.get(key).and_then(|v| v.to_str().ok());
    let accepted = match (header("if-match"), header("if-none-match")) {
        (Some(etag), None) => current.is_some_and(|current| etag == format!("\"{current}\"")),
        (None, Some("*")) => current.is_none(),
        _ => false,
    };
    if !accepted {
        return answer(if current.is_some() { 409 } else { 412 }, 0, Vec::new());
    }
    let etag = current.unwrap_or(0) + 1;
    documents.insert(name, (body.to_vec(), etag));
    answer(201, etag, Vec::new())
}

async fn serve(app: Router) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move { fdai_http_runtime::axum::serve(listener, app).await.unwrap() });
    (port, task)
}

async fn blob_hub(blobs: &Arc<Blobs>) -> (Arc<ReleaseHubState>, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/release-hub/{*name}", fdai_http_runtime::axum::routing::any(blob_api))
        .with_state(Arc::clone(blobs));
    let (port, task) = serve(app).await;
    let store = HubBlobStore::new(
        &format!("http://127.0.0.1:{port}/release-hub"),
        "state/release-hub-state.json",
        true,
    )
    .unwrap();
    let hub = ReleaseHubState::open_with_storage(
        None,
        None,
        None,
        Ok(Some(store)),
        fdai_http_runtime::HubRemotePolicy::from_env("release-hub"),
    );
    (hub, task)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blob_reports_survive_another_replica_and_never_touch_the_catalog() {
    let blobs = Arc::new(Blobs::default());
    let catalog = {
        let mut data = crate::hub_state::PersistedReleaseHubData::fresh();
        data.revision = 3;
        let template = ReleaseHubState::open_ephemeral();
        publish(&template, "0.6.100", true);
        data.releases = template.data.read().unwrap().releases.clone();
        serde_json::to_vec(&data).unwrap()
    };
    blobs
        .documents
        .lock()
        .unwrap()
        .insert(String::from("state/release-hub-state.json"), (catalog.clone(), 1));
    let (hub, task) = blob_hub(&blobs).await;
    let reports = InstallationReports::new(Arc::clone(&hub));
    // Before the catalog is loaded the Hub can't tell which versions it published.
    assert_eq!(reports.record(&fields(body('a', "0.6.100"))).await.unwrap_err().status, 503);
    hub.hydrate_from_blob_if_configured().await.unwrap();

    // The first report creates the document although another replica creates it at the same moment.
    let theirs = parse(&fields(body('b', "0.6.100")), "2026-12-28T00:00:00Z").unwrap();
    let mut document = Document::default();
    document.installations.insert(theirs.installation_key.clone(), theirs);
    *blobs.interfere.lock().unwrap() = Some(serde_json::to_vec(&document).unwrap());
    reports.record(&fields(body('a', "0.6.100"))).await.unwrap();
    reports.record(&fields(body('c', "0.6.100"))).await.unwrap();

    assert_eq!(reports.list(0).await.unwrap().1, 3, "no replica loses a report");
    assert!(hub.require_hydrated().is_ok(), "a conflict here never stops the Hub");
    let documents = blobs.documents.lock().unwrap();
    assert_eq!(documents["state/release-hub-state.json"], (catalog, 1));
    assert_eq!(documents.len(), 2);
    drop(documents);
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_route_accepts_a_report_without_an_account_but_lists_only_for_a_person() {
    let hub = ReleaseHubState::open_ephemeral();
    publish(&hub, "0.6.100", true);
    let (port, task) = serve(crate::hub_routes::build_release_hub_router_with_state(hub)).await;
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: Method, body: String| {
        let request = HttpRequest::builder()
            .method(method)
            .uri(format!("http://127.0.0.1:{port}{PATH}"))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(body)))
            .unwrap();
        client.request(request)
    };
    let accepted = send(Method::POST, body('a', "0.6.100").to_string()).await.unwrap();
    assert_eq!(accepted.status(), StatusCode::ACCEPTED);
    let answer = accepted.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(answer, Bytes::from_static(b"{\"recorded\":true}"));
    assert_eq!(send(Method::GET, String::new()).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    task.abort();
}
