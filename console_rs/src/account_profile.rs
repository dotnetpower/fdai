// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Optional profile photo and organization name for the header account menu.
//!
//! Both lookups are off by default, display only, and never take part in an authorization decision.
//! Contract: `docs/roadmap/interfaces/console-account-menu.md`.
//! - Photo: Microsoft Graph, always for the verified caller, never for an object ID from a request.
//! - Organization name: Azure Resource Manager `GET /tenants`, matched to the verified tenant ID, or
//!   the name that the installer recorded when that answer has no name.
//! - Every failure means "no value"; the menu then keeps the initials and the tenant ID.

use axum::{
    body::Bytes,
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use fdai_adapter_cloud::{model_provisioning::AzureAuthMode, KeylessAzureAdapter};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use http_body_util::{BodyExt, Full, Limited};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const PHOTO_URL: &str = "/api/v1/auth/self/photo";
const MAX_PHOTO_BYTES: usize = 256 * 1024;
const MAX_TENANTS_BYTES: usize = 1024 * 1024;
const MAX_NAME_CHARS: usize = 160;
const MAX_CACHE_ENTRIES: usize = 256;
const HTTP_TIMEOUT: Duration = Duration::from_secs(3);
const TOKEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a status request may wait for a name that is not cached yet.
const ORG_NAME_WAIT: Duration = Duration::from_millis(1500);
const ORG_NAME_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const PHOTO_TTL: Duration = Duration::from_secs(60 * 60);
const MISS_TTL: Duration = Duration::from_secs(10 * 60);
const IN_FLIGHT_TTL: Duration = Duration::from_secs(15);

/// Whose keyless credential reads the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileCredential {
    /// The Console managed identity of a deployed installation.
    ConsoleIdentity,
    /// The developer's own `az login` session in local mode.
    LocalAzureCli,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Photo {
    content_type: &'static str,
    bytes: Bytes,
}

/// Bounded in-memory cache. A stored `None` remembers "no value" so that a failure is not retried
/// on every page load.
pub(crate) struct TtlCache<T>(Mutex<HashMap<String, (Instant, Option<T>)>>);

impl<T: Clone> TtlCache<T> {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, Option<T>)>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn get(&self, key: &str) -> Option<Option<T>> {
        let entries = self.entries();
        let (expires_at, value) = entries.get(key)?;
        (*expires_at > Instant::now()).then(|| value.clone())
    }

    pub(crate) fn put(&self, key: &str, value: Option<T>, ttl: Duration) {
        let now = Instant::now();
        let mut entries = self.entries();
        if entries.len() >= MAX_CACHE_ENTRIES && !entries.contains_key(key) {
            entries.retain(|_, (expires_at, _)| *expires_at > now);
            if entries.len() >= MAX_CACHE_ENTRIES {
                let soonest = entries.iter().min_by_key(|(_, entry)| entry.0).map(|(k, _)| k.clone());
                if let Some(soonest) = soonest {
                    entries.remove(&soonest);
                }
            }
        }
        entries.insert(key.to_string(), (now + ttl, value));
    }
}

static PHOTOS: LazyLock<TtlCache<Photo>> = LazyLock::new(TtlCache::new);
static ORG_NAMES: LazyLock<TtlCache<String>> = LazyLock::new(TtlCache::new);

fn setting_is(value: Option<&str>, expected: &str) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
}

pub(crate) fn photo_enabled() -> bool {
    setting_is(fdai_contracts::runtime_settings::var("FDAI_CONSOLE_ACCOUNT_PHOTO").ok().as_deref(), "graph")
}

fn org_name_enabled() -> bool {
    setting_is(fdai_contracts::runtime_settings::var("FDAI_CONSOLE_ORG_NAME").ok().as_deref(), "arm")
}

/// Fixed `(Microsoft Graph, Azure Resource Manager)` hosts of the active Azure cloud. The value
/// comes from the deployment environment, never from a request.
fn cloud_endpoints(authority_host: Option<&str>) -> (&'static str, &'static str) {
    let host = authority_host
        .map(|v| v.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase());
    match host.as_deref() {
        Some("login.microsoftonline.us") => {
            ("https://graph.microsoft.us", "https://management.usgovcloudapi.net")
        }
        Some("login.chinacloudapi.cn" | "login.partner.microsoftonline.cn") => {
            ("https://microsoftgraph.chinacloudapi.cn", "https://management.chinacloudapi.cn")
        }
        _ => ("https://graph.microsoft.com", "https://management.azure.com"),
    }
}

pub(crate) fn active_endpoints() -> (&'static str, &'static str) {
    cloud_endpoints(std::env::var("AZURE_AUTHORITY_HOST").ok().as_deref())
}

pub(crate) fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

pub(crate) async fn bearer_for(resource: &str, credential: ProfileCredential) -> Option<String> {
    static ADAPTER: OnceLock<Option<KeylessAzureAdapter>> = OnceLock::new();
    let adapter = ADAPTER.get_or_init(|| KeylessAzureAdapter::try_new(None).ok()).as_ref()?;
    let mode = match credential {
        ProfileCredential::ConsoleIdentity => AzureAuthMode::FdaiExecutionIdentity,
        ProfileCredential::LocalAzureCli => AzureAuthMode::SignedInUser,
    };
    let token = adapter.acquire_bearer_token_for_mode(resource, mode, None, None);
    let (token, _) = tokio::time::timeout(TOKEN_TIMEOUT, token).await.ok()?.ok()?;
    Some(token)
}

/// One GET without redirects or retries. `None` covers transport errors, timeouts, any status other
/// than 200, and bodies over `limit`.
async fn get_bounded(url: &str, bearer: &str, limit: usize) -> Option<Bytes> {
    get_answer(url, bearer, limit, HTTP_TIMEOUT).await.ok()
}

/// Like [`get_bounded`], but a refused request carries its status. `Err(None)` means that no complete
/// answer came back.
pub(crate) async fn get_answer(
    url: &str,
    bearer: &str,
    limit: usize,
    wait: Duration,
) -> Result<Bytes, Option<StatusCode>> {
    ask(axum::http::Request::get(url), bearer, Bytes::new(), limit, wait).await
}

/// A question that is too long for an address. It reads and changes nothing.
pub(crate) async fn post_question(
    url: &str,
    bearer: &str,
    body: Vec<u8>,
    limit: usize,
    wait: Duration,
) -> Result<Bytes, Option<StatusCode>> {
    let request = axum::http::Request::post(url).header(header::CONTENT_TYPE, "application/json");
    ask(request, bearer, Bytes::from(body), limit, wait).await
}

async fn ask(
    request: axum::http::request::Builder,
    bearer: &str,
    body: Bytes,
    limit: usize,
    wait: Duration,
) -> Result<Bytes, Option<StatusCode>> {
    let connector = HttpsConnectorBuilder::new().with_webpki_roots();
    #[cfg(not(test))]
    let connector = connector.https_only();
    #[cfg(test)]
    let connector = connector.https_or_http();
    let client: Client<_, Full<Bytes>> =
        Client::builder(TokioExecutor::new()).build(connector.enable_http1().build());
    let request = request
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
        .header(header::USER_AGENT, "fdai-console-account-menu/1.0")
        // Microsoft Graph searches the directory only with this header. Other services ignore it.
        .header("ConsistencyLevel", "eventual")
        .body(Full::new(body))
        .map_err(|_| None)?;
    tokio::time::timeout(wait, async {
        let response = client.request(request).await.map_err(|_| None)?;
        if response.status() != StatusCode::OK {
            return Err(Some(response.status()));
        }
        let body = Limited::new(response.into_body(), limit).collect().await.map_err(|_| None)?;
        Ok(body.to_bytes())
    })
    .await
    .unwrap_or(Err(None))
}

async fn fetch_photo(graph: &str, object_id: &str, bearer: &str) -> Option<Photo> {
    let url = format!("{graph}/v1.0/users/{object_id}/photos/96x96/$value");
    let bytes = get_bounded(&url, bearer, MAX_PHOTO_BYTES).await?;
    let content_type = if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else {
        return None;
    };
    Some(Photo { content_type, bytes })
}

async fn fetch_org_name(arm: &str, tenant_id: &str, bearer: &str) -> Option<String> {
    let url = format!("{arm}/tenants?api-version=2022-12-01");
    let body = get_bounded(&url, bearer, MAX_TENANTS_BYTES).await?;
    let payload: Value = serde_json::from_slice(&body).ok()?;
    let tenant = payload.get("value")?.as_array()?.iter().find(|row| {
        row.get("tenantId")
            .and_then(Value::as_str)
            .is_some_and(|id| id.eq_ignore_ascii_case(tenant_id))
    })?;
    usable_name(tenant.get("displayName")?.as_str()?)
}

fn usable_name(name: &str) -> Option<String> {
    let name = name.trim();
    let usable = !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control);
    usable.then(|| name.to_string())
}

/// Name recorded at installation, valid only for the tenant that the installation accepts. Azure
/// Resource Manager can omit the name for a managed identity, and a private network can block it.
fn recorded_org_name(name: Option<&str>, accepted_tenant: Option<&str>, tenant: &str) -> Option<String> {
    accepted_tenant.filter(|id| id.trim().eq_ignore_ascii_case(tenant))?;
    usable_name(name?)
}

/// Organization name of the verified tenant. A name that is not cached yet is looked up in the
/// background, so a slow Azure answer delays the caller by at most [`ORG_NAME_WAIT`], and not at all
/// when the installer recorded a name.
pub(crate) async fn organization_name(
    tenant_id: Option<&str>,
    credential: ProfileCredential,
) -> Option<String> {
    if !org_name_enabled() {
        return None;
    }
    let tenant = tenant_id.filter(|id| is_uuid(id))?.to_ascii_lowercase();
    let recorded = recorded_org_name(
        fdai_contracts::runtime_settings::var("FDAI_CONSOLE_ORG_DISPLAY_NAME").ok().as_deref(),
        std::env::var("FDAI_ENTRA_TENANT_ID").ok().as_deref(),
        &tenant,
    );
    if let Some(cached) = ORG_NAMES.get(&tenant) {
        return cached.or(recorded);
    }
    ORG_NAMES.put(&tenant, None, IN_FLIGHT_TTL);
    let lookup = tokio::spawn(async move {
        let (_, arm) = active_endpoints();
        let name = match bearer_for(arm, credential).await {
            Some(bearer) => fetch_org_name(arm, &tenant, &bearer).await,
            None => None,
        };
        let ttl = if name.is_some() { ORG_NAME_TTL } else { MISS_TTL };
        ORG_NAMES.put(&tenant, name.clone(), ttl);
        name
    });
    if recorded.is_some() {
        return recorded;
    }
    tokio::time::timeout(ORG_NAME_WAIT, lookup).await.ok()?.ok()?
}

/// Photo of the caller. `object_id` MUST come from the verified sign-in.
pub(crate) async fn photo(object_id: &str, credential: ProfileCredential) -> Option<Photo> {
    if !photo_enabled() || !is_uuid(object_id) {
        return None;
    }
    let key = object_id.to_ascii_lowercase();
    if let Some(cached) = PHOTOS.get(&key) {
        return cached;
    }
    let (graph, _) = active_endpoints();
    let photo = match bearer_for(graph, credential).await {
        Some(bearer) => fetch_photo(graph, &key, &bearer).await,
        None => None,
    };
    let ttl = if photo.is_some() { PHOTO_TTL } else { MISS_TTL };
    PHOTOS.put(&key, photo.clone(), ttl);
    photo
}

/// `200` with the image, or `204` when there is none.
pub(crate) fn photo_response(photo: Option<Photo>) -> Response {
    let mut response = match photo {
        Some(photo) => {
            ([(header::CONTENT_TYPE, photo.content_type)], photo.bytes).into_response()
        }
        None => StatusCode::NO_CONTENT.into_response(),
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, routing::get, Json, Router};
    use serde_json::json;

    const OID: &str = "00000000-0000-0000-0000-00000000000a";
    const TENANT: &str = "00000000-0000-0000-0000-00000000000b";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    async fn photo_from(status: StatusCode, body: Vec<u8>) -> Option<Photo> {
        let route = format!("/v1.0/users/{OID}/photos/96x96/$value");
        let app = Router::new().route(
            &route,
            get(move |request: Request| async move {
                assert_eq!(request.headers()[header::AUTHORIZATION], "Bearer fixture-token");
                (status, [(header::CONTENT_TYPE, "text/html")], body)
            }),
        );
        fetch_photo(&serve(app).await, OID, "fixture-token").await
    }

    #[tokio::test]
    async fn photo_accepts_only_small_jpeg_or_png() {
        let png = photo_from(StatusCode::OK, PNG.to_vec()).await.unwrap();
        assert_eq!((png.content_type, &png.bytes[..]), ("image/png", PNG));
        let jpeg = photo_from(StatusCode::OK, vec![0xFF, 0xD8, 0xFF, 0xE0]).await.unwrap();
        assert_eq!(jpeg.content_type, "image/jpeg");

        assert_eq!(photo_from(StatusCode::NOT_FOUND, PNG.to_vec()).await, None);
        assert_eq!(photo_from(StatusCode::FORBIDDEN, Vec::new()).await, None);
        assert_eq!(photo_from(StatusCode::OK, b"<svg onload=alert(1)>".to_vec()).await, None);
        let mut oversized = PNG.to_vec();
        oversized.resize(MAX_PHOTO_BYTES + 1, 0);
        assert_eq!(photo_from(StatusCode::OK, oversized).await, None);
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let app = Router::new()
            .route("/start", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/other")]) }))
            .route("/other", get(|| async { "followed" }));
        assert_eq!(get_bounded(&format!("{}/start", serve(app).await), "t", 64).await, None);
    }

    #[tokio::test]
    async fn a_slow_answer_times_out() {
        let app = Router::new().route(
            "/slow",
            get(|| async {
                tokio::time::sleep(HTTP_TIMEOUT * 4).await;
                "late"
            }),
        );
        let url = format!("{}/slow", serve(app).await);
        let started = Instant::now();
        assert_eq!(get_bounded(&url, "t", 64).await, None);
        assert!(started.elapsed() < HTTP_TIMEOUT * 2);
    }

    async fn org_name_from(payload: Value) -> Option<String> {
        let app = Router::new().route("/tenants", get(move || async move { Json(payload) }));
        fetch_org_name(&serve(app).await, TENANT, "t").await
    }

    #[tokio::test]
    async fn org_name_matches_only_the_verified_tenant() {
        let row = |id: &str, name: Value| json!({"tenantId": id, "displayName": name});
        let named = json!({"value": [row(OID, json!("Other")), row(TENANT, json!(" Contoso "))]});
        assert_eq!(org_name_from(named).await.as_deref(), Some("Contoso"));

        for payload in [
            json!({"value": [row(OID, json!("Other"))]}),
            json!({"value": [{"tenantId": TENANT}]}),
            json!({"value": [row(TENANT, json!("line\nbreak"))]}),
            json!({"value": [row(TENANT, json!("n".repeat(MAX_NAME_CHARS + 1)))]}),
            json!({"error": "denied"}),
        ] {
            assert_eq!(org_name_from(payload.clone()).await, None, "{payload}");
        }
    }

    #[test]
    fn a_recorded_name_belongs_to_the_accepted_tenant() {
        let recorded = |name, accepted| recorded_org_name(name, accepted, TENANT);
        let upper = TENANT.to_uppercase();
        assert_eq!(recorded(Some(" Contoso "), Some(&upper)).as_deref(), Some("Contoso"));
        assert_eq!(recorded(Some("Contoso"), Some(OID)), None);
        assert_eq!(recorded(Some("Contoso"), None), None);
        assert_eq!(recorded(None, Some(TENANT)), None);
        for bad in ["", "  ", "line\nbreak", &"n".repeat(MAX_NAME_CHARS + 1)] {
            assert_eq!(recorded(Some(bad), Some(TENANT)), None, "{bad:?}");
        }
    }

    #[test]
    fn cache_expires_and_stays_bounded() {
        let cache = TtlCache::new();
        cache.put("expired", Some(0), Duration::ZERO);
        assert_eq!(cache.get("expired"), None);
        cache.put("miss", None::<usize>, MISS_TTL);
        assert_eq!(cache.get("miss"), Some(None));
        for i in 0..MAX_CACHE_ENTRIES + 10 {
            cache.put(&i.to_string(), Some(i), PHOTO_TTL);
        }
        assert_eq!(cache.entries().len(), MAX_CACHE_ENTRIES);
        let newest = MAX_CACHE_ENTRIES + 9;
        assert_eq!(cache.get(&newest.to_string()), Some(Some(newest)));
    }

    #[test]
    fn settings_ids_and_hosts_are_strict() {
        assert!(setting_is(Some(" Graph "), "graph"));
        assert!(!setting_is(Some("1"), "graph") && !setting_is(None, "graph"));
        assert!(is_uuid(OID));
        for bad in ["me", "../me", "00000000-0000-0000-0000-00000000000g", "", "oid-reader-1"] {
            assert!(!is_uuid(bad), "{bad}");
        }
        let public = ("https://graph.microsoft.com", "https://management.azure.com");
        assert_eq!(cloud_endpoints(None), public);
        assert_eq!(cloud_endpoints(Some("https://evil.example/")), public);
        assert_eq!(
            cloud_endpoints(Some("https://login.microsoftonline.us/")).0,
            "https://graph.microsoft.us"
        );
    }

    #[test]
    fn photo_response_is_private_and_typed() {
        let photo = Photo { content_type: "image/png", bytes: Bytes::from_static(PNG) };
        for (photo, status) in [(Some(photo), StatusCode::OK), (None, StatusCode::NO_CONTENT)] {
            let response = photo_response(photo);
            assert_eq!(response.status(), status);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
            assert_eq!(response.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        }
    }
}
