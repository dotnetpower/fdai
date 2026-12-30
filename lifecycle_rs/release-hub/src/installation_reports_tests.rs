// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_blob_store::HubBlobStore;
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
                status: None,
                status_before: None,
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
pub(crate) struct Blobs {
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

pub(crate) async fn blob_store(blobs: &Arc<Blobs>) -> (HubBlobStore, tokio::task::JoinHandle<()>) {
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
    (store, task)
}

async fn blob_hub(blobs: &Arc<Blobs>) -> (Arc<ReleaseHubState>, tokio::task::JoinHandle<()>) {
    let (store, task) = blob_store(blobs).await;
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

fn status_query(key: char, code: &str) -> String {
    format!("installation={}&status={}", key.to_string().repeat(64), code.replace('+', "%2B"))
}

#[test]
fn reads_a_status_query_strictly() {
    let code = HealthCode::new("0.7.5", &["N21", "D13", "S11", "C11", "J11", "P11", "M11"], 1).text();
    assert!(code.contains('+'), "more findings than fit are counted: {code}");
    let key = "a".repeat(64);
    assert_eq!(parse_status_query(&status_query('a', &code)), Some((key.clone(), code.clone())));
    assert_eq!(parse_status_query(&status_query('a', UNREAD)), Some((key.clone(), String::from(UNREAD))));
    let changed = code.replacen("N21", "N11", 1);
    for bad in [
        String::new(),
        String::from("status"),
        format!("installation={key}"),
        format!("installation=abc&status={UNREAD}"),
        format!("installation={key}&status=%3Cscript%3E"),
        format!("installation={key}&status={UNREAD}&status={UNREAD}"),
        status_query('a', &changed),
        format!("{}&x={}", status_query('a', UNREAD), "y".repeat(600)),
    ] {
        assert_eq!(parse_status_query(&bad), None, "{bad}");
    }
}

#[tokio::test]
async fn keeps_the_last_code_and_when_it_came() {
    let mut document = Document::default();
    let now = 1_800_000_000;
    let key = "a".repeat(64);
    let healthy = HealthCode::new("0.6.100", &[], 0).text();
    assert!(!apply_status(&mut document, &key, &healthy, now), "an unknown installation is not stored");
    let report = parse(&fields(body('a', "0.6.100")), "2026-12-28T00:00:00Z").unwrap();
    apply(&mut document, report.clone()).unwrap();

    assert!(apply_status(&mut document, &key, &healthy, now));
    assert!(!apply_status(&mut document, &key, &healthy, now + 60), "the update after its preview");
    assert!(apply_status(&mut document, &key, UNREAD, now + 3_600));
    // The report after the update keeps the status.
    apply(&mut document, report).unwrap();
    let status = document.installations[&key].status.clone().unwrap();
    assert_eq!((status.code.as_str(), status.code_at), (healthy.as_str(), format_unix_rfc3339(now)));
    assert_eq!(status.unread_at, format_unix_rfc3339(now + 3_600));

    let failing = HealthCode::new("0.6.101", &["D21"], 0).text();
    assert!(apply_status(&mut document, &key, &failing, now + 3_700));
    let status = document.installations[&key].status.clone().unwrap();
    assert_eq!((status.code, status.unread_at), (failing, String::new()));

    // A document of an earlier Release Hub has no status.
    let old = r#"{"installations":{"k":{"installation_key":"k","subscription_id":"s","release_version":"1.0.0",
        "region":"r","operation":"install","first_reported_at":"t","last_reported_at":"t"}}}"#;
    assert_eq!(serde_json::from_str::<Document>(old).unwrap().installations["k"].status, None);
}

#[test]
fn keeps_the_state_before_an_update_beside_the_one_after_it() {
    let mut document = Document::default();
    let now = 1_800_000_000;
    let key = "a".repeat(64);
    let report = |version: &str, at: u64| {
        let mut fields = fields(body('a', version));
        fields.insert(String::from("operation"), json!("update"));
        parse(&fields, &format_unix_rfc3339(at)).unwrap()
    };
    apply(&mut document, report("0.7.1", now)).unwrap();
    // Its Console was stopped, but starting it would not help: this version writes no code.
    assert!(apply_status(&mut document, &key, STOPPED, now + 1_000));
    apply(&mut document, report("0.7.13", now + 1_400)).unwrap();
    let after = HealthCode::new("0.7.13", &["M12"], 0).text();
    assert!(apply_status(&mut document, &key, &after, now + 1_500));
    let row = document.installations[&key].clone();
    let before = row.status_before.unwrap();
    assert_eq!((before.unread_reason.as_str(), before.release_version.as_str()), ("unsupported", "0.7.1"));
    let status = row.status.unwrap();
    assert_eq!((status.code, status.release_version.as_str()), (after.clone(), "0.7.13"));

    // The next update: stopped first, then readable, and nothing readable after it.
    assert!(apply_status(&mut document, &key, STOPPED, now + 9_000));
    assert_eq!(document.installations[&key].status.as_ref().unwrap().unread_reason, "stopped");
    assert!(apply_status(&mut document, &key, &after, now + 9_100));
    apply(&mut document, report("0.7.14", now + 9_200)).unwrap();
    assert_eq!(document.installations[&key].status_before, None);
    assert!(apply_status(&mut document, &key, UNREAD, now + 9_300), "the pause for repeats is about one version");
    let row = &document.installations[&key];
    assert_eq!(row.status_before.as_ref().unwrap().code, after);
    let status = row.status.as_ref().unwrap();
    assert_eq!((status.code.as_str(), status.unread_reason.as_str()), ("", ""));
}

#[test]
fn knows_which_versions_write_a_code() {
    for (version, without) in [("0.6.104", true), ("0.7.6", true), ("0.7.7", false), ("0.7.13", false), ("1.0.0-rc.1", false), ("x", false)] {
        assert_eq!(without_status_code(version), without, "{version}");
    }
}

#[tokio::test]
async fn limits_statuses_apart_from_reports() {
    let reports = reports();
    reports.record(&fields(body('a', "0.6.100"))).await.unwrap();
    let minute = now_unix_secs() / 60;
    {
        let mut shared = reports.shared.lock().await;
        shared.window_minute = minute;
        shared.window_statuses = MAX_STATUS_PER_MINUTE;
    }
    reports.record_status(&"a".repeat(64), UNREAD).await.unwrap();
    let stored = reports.list(0).await.unwrap().0[0].status.is_some();
    if now_unix_secs() / 60 == minute {
        assert!(!stored);
        reports.record(&fields(body('b', "0.6.100"))).await.unwrap();
    }
}

#[tokio::test]
async fn a_status_beside_the_list_request_is_stored_after_the_answer() {
    let reports = Arc::new(reports());
    reports.record(&fields(body('a', "0.6.100"))).await.unwrap();
    reports.note_status("installation=nonsense&status=1");
    reports.note_status(&status_query('b', UNREAD));
    let code = HealthCode::new("0.6.100", &["N21"], 0).text();
    reports.note_status(&status_query('a', &code));
    let mut status = None;
    for _ in 0..200 {
        let rows = reports.list(0).await.unwrap().0;
        assert_eq!(rows.len(), 1, "a status never adds an installation");
        status.clone_from(&rows[0].status);
        if status.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(status.unwrap().code, code);
}

#[tokio::test]
async fn the_release_list_is_the_same_with_any_status_in_its_address() {
    let app = crate::hub_routes::build_release_hub_router_with_state(ReleaseHubState::open_ephemeral());
    let (port, task) = serve(app).await;
    let list = |query: String| async move {
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let uri = format!("http://127.0.0.1:{port}/v1/catalog/export{query}");
        let answer = client.request(HttpRequest::get(&uri).body(Full::default()).unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK, "{uri}");
        assert!(answer.headers().contains_key("x-fdai-export-signature"));
        let cache = answer.headers()["cache-control"].to_str().unwrap().to_string();
        let raw = answer.into_body().collect().await.unwrap().to_bytes();
        (cache, serde_json::from_slice::<Value>(&raw).unwrap()["releases"].clone())
    };
    let (cache, releases) = list(String::new()).await;
    assert!(cache.contains("public"), "{cache}");
    for query in [
        format!("?{}", status_query('a', UNREAD)),
        format!("?{}", status_query('a', "H1-0.7.5-0-OK-ZZ")),
        String::from("?installation=../../etc&status=%00%FF"),
        format!("?status={}", "A".repeat(4_000)),
        String::from("?&&&=&=="),
    ] {
        assert_eq!(list(query).await, (String::from("no-store"), releases.clone()));
    }
    task.abort();
}
