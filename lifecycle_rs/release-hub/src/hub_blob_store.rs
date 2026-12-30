// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keyless Azure Blob catalog storage, restored from the existing Hub Blob backend.
//! State reads are bounded and writes retain the hydrated ETag for optimistic concurrency.
//! Download storage remains owned by the current downloads implementation.

use crate::hub_downloads::is_loopback_host_header;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::header::{self, HeaderValue};
use fdai_http_runtime::hyper::{Method, Request, StatusCode};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::KeylessAzureAdapter;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;

const AZURE_STORAGE_RESOURCE: &str = "https://storage.azure.com/";
const BLOB_API_VERSION: &str = "2023-11-03";
const MAX_STATE_BLOB_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_HTTP_TIMEOUT_SECS: u64 = 15;
const READY_PROBE_TIMEOUT_SECS: u64 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlobSaveOutcome {
    Saved { etag: String },
    Conflict,
}

type SharedBlobClient = Client<
    fdai_http_runtime::hyper_rustls::HttpsConnector<
        fdai_http_runtime::hyper_util::client::legacy::connect::HttpConnector,
    >,
    Full<Bytes>,
>;

#[derive(Clone)]
pub struct HubBlobStore {
    container_url: String,
    state_blob_name: String,
    allow_anonymous_loopback: bool,
    http_client: SharedBlobClient,
    azure_auth: Option<Arc<KeylessAzureAdapter>>,
    last_etag: Arc<RwLock<Option<String>>>,
    write_lock: Arc<Mutex<()>>,
}

pub fn validate_blob_container_url(raw: &str) -> Result<(String, bool), &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err("invalid_blob_container_url");
    }
    if trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains("..")
    {
        return Err("invalid_blob_container_url");
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'[' | b']')
    }) {
        return Err("invalid_blob_container_url");
    }
    let (after_scheme, is_http) = if let Some(rest) = trimmed.strip_prefix("https://") {
        (rest, false)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        (rest, true)
    } else {
        return Err("invalid_blob_container_url");
    };
    let Some((host, container_path)) = after_scheme.split_once('/') else {
        return Err("blob_container_name_required");
    };
    if host.is_empty() || container_path.is_empty() || container_path.contains('/') {
        return Err("blob_container_name_required");
    }
    let is_loopback = is_loopback_host_header(host);
    if is_http && !is_loopback {
        return Err("non_loopback_blob_url_must_use_https");
    }
    Ok((trimmed.to_string(), is_loopback))
}

pub fn validate_blob_rel_path(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() || trimmed.len() > 160 || trimmed.contains("..") || trimmed.contains("//")
    {
        return Err("invalid_blob_rel_path");
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_'))
    {
        return Err("invalid_blob_rel_path");
    }
    Ok(trimmed.to_string())
}

fn build_http_client() -> SharedBlobClient {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    Client::builder(TokioExecutor::new()).build(https)
}

fn response_etag(headers: &fdai_http_runtime::hyper::HeaderMap) -> Result<String, String> {
    headers
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| {
            s.starts_with('"')
                && s.ends_with('"')
                && s.len() > 2
                && !s.chars().any(char::is_control)
        })
        .map(String::from)
        .ok_or_else(|| String::from("blob_state_etag_missing_or_invalid"))
}

impl HubBlobStore {
    pub fn from_env() -> Result<Option<Self>, &'static str> {
        let container_url = match std::env::var("FDAI_RELEASE_HUB_BLOB_CONTAINER_URL") {
            Ok(value) => value,
            Err(std::env::VarError::NotPresent) => return Ok(None),
            Err(_) => return Err("invalid_blob_container_url"),
        };
        let state_name = match std::env::var("FDAI_RELEASE_HUB_BLOB_STATE_NAME") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err("invalid_blob_rel_path"),
        };
        Self::from_settings(
            Some(&container_url),
            state_name.as_deref(),
            matches!(
                std::env::var("FDAI_RELEASE_HUB_BLOB_ALLOW_ANONYMOUS_LOOPBACK")
                    .ok()
                    .as_deref()
                    .map(str::trim),
                Some("1" | "true" | "TRUE" | "yes" | "YES")
            ),
        )
    }

    pub(crate) fn from_settings(
        container_url: Option<&str>,
        state_blob_name: Option<&str>,
        allow_anonymous_loopback: bool,
    ) -> Result<Option<Self>, &'static str> {
        let Some(url) = container_url else {
            return Ok(None);
        };
        Self::new(
            url,
            state_blob_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("state/release-hub-state.json"),
            allow_anonymous_loopback,
        )
        .map(Some)
    }

    pub fn new(
        container_url: &str,
        state_blob_name: &str,
        allow_anonymous_loopback: bool,
    ) -> Result<Self, &'static str> {
        let (container_url, is_loopback) = validate_blob_container_url(container_url)?;
        let state_blob_name = validate_blob_rel_path(state_blob_name)?;
        let anon = allow_anonymous_loopback && is_loopback;
        Ok(Self {
            container_url,
            state_blob_name,
            allow_anonymous_loopback: anon,
            http_client: build_http_client(),
            azure_auth: if anon {
                None
            } else {
                Some(Arc::new(KeylessAzureAdapter::try_new(None)?))
            },
            last_etag: Arc::new(RwLock::new(None)),
            write_lock: Arc::new(Mutex::new(())),
        })
    }

    /// Another document in the same container, with its own ETag and write lock.
    pub(crate) fn sibling(&self, blob_name: &str) -> Result<Self, &'static str> {
        Ok(Self {
            state_blob_name: validate_blob_rel_path(blob_name)?,
            last_etag: Arc::new(RwLock::new(None)),
            write_lock: Arc::new(Mutex::new(())),
            ..self.clone()
        })
    }

    pub fn current_etag(&self) -> Option<String> {
        self.last_etag.read().ok().and_then(|g| g.clone())
    }

    async fn bearer_header(&self) -> Result<Option<HeaderValue>, String> {
        if self.allow_anonymous_loopback {
            return Ok(None);
        }
        let adapter = self
            .azure_auth
            .as_ref()
            .ok_or("azure_keyless_adapter_unavailable")?;
        let token = adapter
            .acquire_bearer_token(AZURE_STORAGE_RESOURCE, None)
            .await
            .map_err(|_| String::from("blob_keyless_authentication_failed"))?;
        HeaderValue::from_str(&format!("Bearer {token}"))
            .map(Some)
            .map_err(|_| String::from("invalid_bearer_header"))
    }

    async fn send_bounded(
        &self,
        method: Method,
        extra_headers: &[(&str, &str)],
        body: Bytes,
        timeout_secs: u64,
    ) -> Result<(StatusCode, fdai_http_runtime::hyper::HeaderMap, Vec<u8>), String> {
        tokio::time::timeout(Duration::from_secs(timeout_secs), async {
            let mut builder = Request::builder()
                .method(method.clone())
                .uri(format!("{}/{}", self.container_url, self.state_blob_name))
                .header("x-ms-version", BLOB_API_VERSION);
            if let Some(auth) = self.bearer_header().await? {
                builder = builder.header(header::AUTHORIZATION, auth);
            }
            for (key, value) in extra_headers {
                builder = builder.header(*key, *value);
            }
            let req = builder
                .body(Full::new(body))
                .map_err(|_| String::from("blob_request_build_failed"))?;
            let resp = self
                .http_client
                .request(req)
                .await
                .map_err(|_| String::from("blob_request_failed"))?;
            let status = resp.status();
            let headers = resp.headers().clone();
            if method != Method::HEAD
                && headers
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<usize>().ok())
                    .is_some_and(|len| len > MAX_STATE_BLOB_BYTES)
            {
                return Err(String::from("blob_response_too_large"));
            }
            let bytes = Limited::new(resp.into_body(), MAX_STATE_BLOB_BYTES)
                .collect()
                .await
                .map_err(|_| String::from("blob_body_read_failed_or_too_large"))?
                .to_bytes();
            Ok((status, headers, bytes.to_vec()))
        })
        .await
        .map_err(|_| String::from("blob_request_timeout"))?
    }

    pub async fn check_ready(&self) -> bool {
        matches!(
            self.send_bounded(Method::HEAD, &[], Bytes::new(), READY_PROBE_TIMEOUT_SECS).await,
            Ok((StatusCode::OK, ref headers, _)) if response_etag(headers).is_ok()
        )
    }

    pub async fn load_state_json(&self) -> Result<Option<(String, String)>, String> {
        let _guard = self.write_lock.lock().await;
        let (status, headers, bytes) = self
            .send_bounded(Method::GET, &[], Bytes::new(), DEFAULT_HTTP_TIMEOUT_SECS)
            .await?;
        if status == StatusCode::NOT_FOUND {
            // A later save must not match a document that is gone.
            *self
                .last_etag
                .write()
                .map_err(|_| String::from("blob_etag_lock_unavailable"))? = None;
            return Ok(None);
        }
        if status != StatusCode::OK {
            return Err(format!("blob_load_state_http_{}", status.as_u16()));
        }
        let etag = response_etag(&headers)?;
        let text = String::from_utf8(bytes).map_err(|_| String::from("blob_state_invalid_utf8"))?;
        *self
            .last_etag
            .write()
            .map_err(|_| String::from("blob_etag_lock_unavailable"))? = Some(etag.clone());
        Ok(Some((text, etag)))
    }

    /// Never refresh an ETag and retry the same stale snapshot after a conflict.
    pub async fn save_state_json_optimistic(
        &self,
        revision: u64,
        json_str: &str,
    ) -> Result<BlobSaveOutcome, String> {
        let _guard = self.write_lock.lock().await;
        let etag = self.current_etag().ok_or("blob_state_not_loaded")?;
        self.put_json(revision, json_str, ("if-match", etag.as_str())).await
    }

    /// Replaces the document that was loaded last, or creates it when the load found none.
    /// Not for the catalog: a missing catalog is a failure and never a new, empty one.
    pub(crate) async fn save_or_create_json(
        &self,
        json_str: &str,
    ) -> Result<BlobSaveOutcome, String> {
        let _guard = self.write_lock.lock().await;
        let etag = self.current_etag();
        let condition = etag
            .as_deref()
            .map_or(("if-none-match", "*"), |etag| ("if-match", etag));
        self.put_json(0, json_str, condition).await
    }

    async fn put_json(
        &self,
        revision: u64,
        json_str: &str,
        condition: (&str, &str),
    ) -> Result<BlobSaveOutcome, String> {
        if json_str.len() > MAX_STATE_BLOB_BYTES {
            return Err(String::from("state_json_exceeds_blob_limit"));
        }
        let revision = revision.to_string();
        let headers = [
            ("x-ms-blob-type", "BlockBlob"),
            ("content-type", "application/json; charset=utf-8"),
            ("x-ms-meta-revision", revision.as_str()),
            condition,
        ];
        let (status, headers, _) = self
            .send_bounded(
                Method::PUT,
                &headers,
                Bytes::copy_from_slice(json_str.as_bytes()),
                DEFAULT_HTTP_TIMEOUT_SECS,
            )
            .await?;
        if matches!(
            status,
            StatusCode::PRECONDITION_FAILED | StatusCode::CONFLICT
        ) {
            return Ok(BlobSaveOutcome::Conflict);
        }
        if !status.is_success() {
            return Err(format!("blob_save_state_http_{}", status.as_u16()));
        }
        let etag = response_etag(&headers)?;
        *self
            .last_etag
            .write()
            .map_err(|_| String::from("blob_etag_lock_unavailable"))? = Some(etag.clone());
        Ok(BlobSaveOutcome::Saved { etag })
    }

    /// Existing mutation handlers persist while holding a synchronous state lock. Use an
    /// independent bounded runtime, including fresh HTTP/auth clients, rather than queueing
    /// an unacknowledged write or depending on the caller's potentially blocked executor.
    pub(crate) fn save_state_json_blocking(
        &self,
        revision: u64,
        json_str: String,
    ) -> Result<BlobSaveOutcome, String> {
        let mut store = self.clone();
        let save = move || {
            std::thread::Builder::new()
                .name(String::from("release-hub-blob-save"))
                .spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| String::from("blob_save_runtime_unavailable"))?;
                    runtime.block_on(async move {
                        store.http_client = build_http_client();
                        if !store.allow_anonymous_loopback {
                            store.azure_auth = Some(Arc::new(
                                KeylessAzureAdapter::try_new(None).map_err(String::from)?,
                            ));
                        }
                        store.save_state_json_optimistic(revision, &json_str).await
                    })
                })
                .map_err(|_| String::from("blob_save_worker_unavailable"))?
                .join()
                .map_err(|_| String::from("blob_save_worker_failed"))?
        };
        if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
            handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
        }) {
            tokio::task::block_in_place(save)
        } else {
            save()
        }
    }
}

#[cfg(test)]
#[path = "hub_blob_store_tests.rs"]
mod tests;
