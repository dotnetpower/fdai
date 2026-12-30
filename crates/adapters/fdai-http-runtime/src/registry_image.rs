// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads a file that a container registry carries as the only layer of an image.
//!
//! The Release Hub reads the published vulnerability data without signing in. An installation reads its own
//! copy with its managed identity, as it does for its images. Every document is checked against its digest.

use crate::http_body_util::{BodyExt as _, Full, Limited};
use crate::hyper::body::Bytes;
use crate::hyper::{Method, Request, Response, StatusCode};
use crate::ring::digest::{Context, SHA256};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt as _;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOCUMENT_TIMEOUT: Duration = Duration::from_secs(30);
/// A large file may take long, but a connection that brings nothing for this time is dead.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_DOCUMENT: usize = 1024 * 1024;
const MANIFEST_TYPE: &str = "application/vnd.oci.image.manifest.v1+json";

type Body = crate::hyper::body::Incoming;

pub struct RegistryImage {
    client: crate::hyper_util::client::legacy::Client<crate::ServiceHttpConnector, Full<Bytes>>,
    host: String,
    repository: String,
    token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub digest: String,
    pub bytes: Vec<u8>,
}

fn plain(value: &str, extra: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') || extra.contains(&b))
}

#[must_use]
pub fn is_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Splits `registry/repository@sha256:...`. A tag before the digest says nothing, because the digest decides.
#[must_use]
pub fn parse_reference(reference: &str) -> Option<(String, String, String)> {
    let (name, digest) = reference.trim().split_once('@')?;
    let (host, repository) = name.split_once('/')?;
    let repository = repository.split_once(':').map_or(repository, |(repository, _)| repository);
    let valid = plain(host, b":") && plain(repository, b"/") && is_digest(digest);
    valid.then(|| (host.to_owned(), repository.to_owned(), digest.to_owned()))
}

fn encoded(value: &str) -> String {
    value.bytes().fold(String::with_capacity(value.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

/// The right to pull `repository`, for a program that reads the image itself. It ends after some minutes and
/// is good for nothing else. `identity_token` is an Azure token for `https://management.azure.com/`.
pub async fn pull_token(host: &str, repository: &str, identity_token: &str) -> Result<String, String> {
    let image = RegistryImage::connect(host, repository, Some(identity_token)).await?;
    image.token.ok_or_else(|| String::from("the registry refused to be read"))
}

/// Why a registry said no. The firewall of an Azure registry answers like a missing permission.
fn refusal(answer: &(StatusCode, Vec<u8>), what: &str) -> String {
    if String::from_utf8_lossy(&answer.1).contains("is not allowed access") {
        return String::from("the registry is closed to this network");
    }
    format!("the registry refused {what} (HTTP {})", answer.0.as_u16())
}

impl RegistryImage {
    /// `identity_token` is an Azure token for `https://management.azure.com/`. Without one, only a registry
    /// that everybody may read answers.
    pub async fn connect(host: &str, repository: &str, identity_token: Option<&str>) -> Result<Self, String> {
        if !plain(host, b":") || !plain(repository, b"/") {
            return Err(String::from("the registry address is not valid"));
        }
        let mut image = Self {
            client: crate::build_service_http_client(CONNECT_TIMEOUT, 2, Duration::from_secs(30)),
            host: host.to_owned(),
            repository: repository.to_owned(),
            token: None,
        };
        let scope = format!("repository:{repository}:pull");
        let read = |answer: &(StatusCode, Vec<u8>), field: &str| {
            let document: Value = serde_json::from_slice(&answer.1).unwrap_or_default();
            document.get(field).and_then(Value::as_str).filter(|_| answer.0.is_success()).map(str::to_owned)
        };
        image.token = match identity_token {
            None => {
                let url = format!("{}/oauth2/token?service={host}&scope={scope}", image.base());
                read(&image.document(Method::GET, &url, String::new()).await?, "access_token")
            }
            Some(identity) => {
                let form = ["grant_type=access_token".to_owned(), format!("service={host}"), format!("access_token={}", encoded(identity))].join("&");
                let answer = image.document(Method::POST, &format!("{}/oauth2/exchange", image.base()), form).await?;
                let refresh = read(&answer, "refresh_token").ok_or_else(|| refusal(&answer, "the sign-in"))?;
                let form = format!(
                    "grant_type=refresh_token&service={host}&scope={}&refresh_token={}",
                    encoded(&scope),
                    encoded(&refresh)
                );
                let answer = image.document(Method::POST, &format!("{}/oauth2/token", image.base()), form).await?;
                Some(read(&answer, "access_token").ok_or_else(|| refusal(&answer, "to be read"))?)
            }
        };
        Ok(image)
    }

    fn base(&self) -> String {
        let plain = format!("http://{}", self.host);
        // Plain HTTP only on this machine, for tests.
        if fdai_contracts::loopback::is_loopback_http_url(&plain) { plain } else { format!("https://{}", self.host) }
    }

    async fn send(&self, method: Method, url: &str, accept: &str, token: Option<&str>, form: String) -> Result<Response<Body>, String> {
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(url) {
            return Err(String::from("the registry names an address without HTTPS"));
        }
        let mut request = Request::builder().method(method.clone()).uri(url).header("accept", accept).header("user-agent", "fdai");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if method == Method::POST {
            request = request.header("content-type", "application/x-www-form-urlencoded");
        }
        let request = request.body(Full::new(Bytes::from(form))).map_err(|_| String::from("the registry address is not valid"))?;
        let host = url.split('/').nth(2).unwrap_or_default().to_owned();
        match tokio::time::timeout(DOCUMENT_TIMEOUT, self.client.request(request)).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(error)) => Err(format!("{host} did not answer ({error})")),
            Err(_) => Err(format!("{host} did not answer in time")),
        }
    }

    async fn small(answer: Response<Body>) -> Result<(StatusCode, Vec<u8>), String> {
        let status = answer.status();
        let body = tokio::time::timeout(DOCUMENT_TIMEOUT, Limited::new(answer.into_body(), MAX_DOCUMENT).collect()).await;
        match body {
            Ok(Ok(body)) => Ok((status, body.to_bytes().to_vec())),
            _ => Err(String::from("the answer of the registry stopped or was too large")),
        }
    }

    async fn document(&self, method: Method, url: &str, form: String) -> Result<(StatusCode, Vec<u8>), String> {
        Self::small(self.send(method, url, "application/json", None, form).await?).await
    }

    /// The image manifest of a tag or a digest. `None` means that the registry doesn't have it.
    pub async fn manifest(&self, reference: &str) -> Result<Option<Manifest>, String> {
        if !is_digest(reference) && !plain(reference, b"") {
            return Err(String::from("the image version is not valid"));
        }
        let url = format!("{}/v2/{}/manifests/{reference}", self.base(), self.repository);
        let answer = self.send(Method::GET, &url, MANIFEST_TYPE, self.token.as_deref(), String::new()).await?;
        let (status, bytes) = Self::small(answer).await?;
        match status.as_u16() {
            200 => {}
            404 => return Ok(None),
            status => return Err(format!("{} answered HTTP {status}", self.host)),
        }
        let digest = format!("sha256:{}", hex(crate::ring::digest::digest(&SHA256, &bytes).as_ref()));
        if is_digest(reference) && digest != reference {
            return Err(String::from("the registry returned another document"));
        }
        Ok(Some(Manifest { digest, bytes }))
    }

    /// Writes one layer to `target`, and removes the file again when its size or its digest is wrong.
    pub async fn layer_to_file(&self, digest: &str, bytes: u64, target: &Path) -> Result<(), String> {
        let written = self.write_layer(digest, bytes, target).await;
        if written.is_err() {
            let _ = tokio::fs::remove_file(target).await;
        }
        written
    }

    async fn write_layer(&self, digest: &str, bytes: u64, target: &Path) -> Result<(), String> {
        if !is_digest(digest) {
            return Err(String::from("the layer has no digest"));
        }
        let url = format!("{}/v2/{}/blobs/{digest}", self.base(), self.repository);
        let mut answer = self.send(Method::GET, &url, "*/*", self.token.as_deref(), String::new()).await?;
        if answer.status().is_redirection() {
            // The storage host must never see the token.
            let next = answer.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
            answer = self.send(Method::GET, &next, "*/*", None, String::new()).await?;
        }
        if answer.status() != StatusCode::OK {
            return Err(format!("the registry answered HTTP {} for the file", answer.status().as_u16()));
        }
        let to_text = |error: std::io::Error| format!("the file could not be stored: {error}");
        let mut file = tokio::fs::File::create(target).await.map_err(to_text)?;
        let (mut body, mut sum, mut read) = (answer.into_body(), Context::new(&SHA256), 0_u64);
        loop {
            let frame = tokio::time::timeout(SILENCE_TIMEOUT, body.frame()).await;
            let Some(frame) = frame.map_err(|_| String::from("the download stopped"))? else { break };
            let frame = frame.map_err(|error| format!("the download stopped: {error}"))?;
            let Some(part) = frame.data_ref() else { continue };
            read += part.len() as u64;
            if read > bytes {
                return Err(String::from("the file is larger than announced"));
            }
            sum.update(part);
            file.write_all(part).await.map_err(to_text)?;
        }
        file.flush().await.map_err(to_text)?;
        if read != bytes || Some(hex(sum.finish().as_ref()).as_str()) != digest.strip_prefix("sha256:") {
            return Err(String::from("the file does not have the announced checksum"));
        }
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::axum::extract::{Path as Named, State};
    use crate::axum::http::HeaderMap;
    use crate::axum::response::{IntoResponse, Redirect};
    use crate::axum::routing::{get, post};
    use crate::axum::Router;

    #[test]
    fn only_complete_references_are_read() {
        let digest = format!("sha256:{}", "a".repeat(64));
        assert!(parse_reference(&format!("registry.example.com/data/list@{digest}")).is_some());
        for wrong in ["registry.example.com/list:latest", "list@sha256:1", "a b/list@sha256:1"] {
            assert!(parse_reference(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_closed_network_is_not_a_missing_permission() {
        let said = |body: &str| refusal(&(StatusCode::FORBIDDEN, body.as_bytes().to_vec()), "the sign-in");
        assert_eq!(said(r#"{"errors":[{"code":"DENIED","message":"client with IP is not allowed access."}]}"#), "the registry is closed to this network");
        assert_eq!(said("{}"), "the registry refused the sign-in (HTTP 403)");
    }

    #[tokio::test]
    async fn the_identity_is_exchanged_and_never_sent_to_the_storage_host() {
        let content = b"package".to_vec();
        let digest = format!("sha256:{}", hex(crate::ring::digest::digest(&SHA256, &content).as_ref()));
        let blob = |State(content): State<Vec<u8>>, headers: HeaderMap| async move {
            if headers.contains_key("authorization") { StatusCode::BAD_REQUEST.into_response() } else { content.into_response() }
        };
        let app = Router::new()
            .route("/oauth2/exchange", post(|form: String| async move {
                assert!(form.contains("access_token=id%2Fentity"));
                r#"{"refresh_token":"refresh"}"#
            }))
            .route("/oauth2/token", post(|| async { r#"{"access_token":"read"}"# }))
            .route("/v2/data/blobs/{digest}", get(|headers: HeaderMap, Named(_): Named<String>| async move {
                let host = headers.get("host").unwrap().to_str().unwrap().to_owned();
                match headers.get("authorization").and_then(|v| v.to_str().ok()) {
                    Some("Bearer read") => Redirect::temporary(&format!("http://{host}/storage")).into_response(),
                    _ => StatusCode::UNAUTHORIZED.into_response(),
                }
            }))
            .route("/storage", get(blob))
            .with_state(content.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move { crate::axum::serve(listener, app).await });
        let image = RegistryImage::connect(&host, "data", Some("id/entity")).await.unwrap();
        let file = std::env::temp_dir().join(format!("fdai-registry-image-{}", std::process::id()));
        image.layer_to_file(&digest, 7, &file).await.unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), content);
        assert!(image.layer_to_file(&digest, 6, &file).await.is_err());
        assert!(!file.exists());
        let _ = std::fs::remove_file(&file);
    }
}
