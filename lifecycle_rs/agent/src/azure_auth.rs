// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Azure Managed Identity & Entra ID Bearer token provider for `fdai-agent`.
//!
//! Supports Azure Container Apps (`IDENTITY_ENDPOINT` + `IDENTITY_HEADER`), Azure VM IMDS
//! (`169.254.169.254`), and static bearer injection for local/mocked verification without
//! spawning external `az` CLI processes.

use crate::executor::BoxFuture;
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

const MAX_TOKEN_BODY_BYTES: usize = 64 * 1024;
const TOKEN_REFRESH_MARGIN_SECS: u64 = 120;
const IMDS_TOKEN_ENDPOINT: &str = "http://169.254.169.254/metadata/identity/oauth2/token";

pub const ARM_RESOURCE_URI: &str = "https://management.azure.com/";

pub trait AzureTokenProvider: Send + Sync {
    fn acquire_token<'a>(&'a self, resource: &'a str) -> BoxFuture<'a, Result<Option<String>, String>>;
}

#[derive(Clone, Debug, Default)]
pub struct NoopTokenProvider;

impl AzureTokenProvider for NoopTokenProvider {
    fn acquire_token<'a>(&'a self, _resource: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone, Debug)]
pub struct StaticTokenProvider {
    token: String,
}

impl StaticTokenProvider {
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
        }
    }
}

impl AzureTokenProvider for StaticTokenProvider {
    fn acquire_token<'a>(&'a self, _resource: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        let tok = self.token.clone();
        Box::pin(async move { Ok(Some(tok)) })
    }
}

#[derive(Clone, Debug)]
struct CachedToken {
    access_token: String,
    expires_on_unix: u64,
}

#[derive(Clone, Debug)]
pub struct ManagedIdentityConfig {
    pub identity_endpoint: Option<String>,
    pub identity_header: Option<String>,
    pub client_id: Option<String>,
}

impl ManagedIdentityConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let identity_endpoint = std::env::var("IDENTITY_ENDPOINT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let identity_header = std::env::var("IDENTITY_HEADER")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let client_id = std::env::var("FDAI_AGENT_AZURE_CLIENT_ID")
            .or_else(|_| std::env::var("AZURE_CLIENT_ID"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            identity_endpoint,
            identity_header,
            client_id,
        }
    }
}

#[derive(Clone)]
pub struct ManagedIdentityTokenProvider {
    config: ManagedIdentityConfig,
    cache: Arc<Mutex<BTreeMap<String, CachedToken>>>,
}

impl ManagedIdentityTokenProvider {
    #[must_use]
    pub fn new(config: ManagedIdentityConfig) -> Self {
        Self {
            config,
            cache: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        Self::new(ManagedIdentityConfig::from_env())
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn url_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn parse_expires_on(doc: &Value, now_unix: u64) -> u64 {
    if let Some(n) = doc.get("expires_on").and_then(Value::as_u64) {
        return n;
    }
    if let Some(s) = doc.get("expires_on").and_then(Value::as_str) {
        if let Ok(n) = s.trim().parse::<u64>() {
            return n;
        }
    }
    if let Some(n) = doc.get("expires_in").and_then(Value::as_u64) {
        return now_unix.saturating_add(n);
    }
    if let Some(s) = doc.get("expires_in").and_then(Value::as_str) {
        if let Ok(n) = s.trim().parse::<u64>() {
            return now_unix.saturating_add(n);
        }
    }
    now_unix.saturating_add(300)
}

async fn fetch_mi_token(cfg: &ManagedIdentityConfig, resource: &str) -> Result<CachedToken, String> {
    let trimmed = resource.trim();
    if trimmed.is_empty() {
        return Err(String::from("managed identity resource URI must not be empty"));
    }
    let enc_res = url_encode_query_value(trimmed);
    let client_q = cfg
        .client_id
        .as_deref()
        .map(|cid| format!("&client_id={}", url_encode_query_value(cid)))
        .unwrap_or_default();

    let (url, auth_header_name, auth_header_val) = match (
        cfg.identity_endpoint.as_deref(),
        cfg.identity_header.as_deref(),
    ) {
        (Some(ep), Some(hdr)) => {
            let sep = if ep.contains('?') { '&' } else { '?' };
            (
                format!("{ep}{sep}api-version=2019-08-01&resource={enc_res}{client_q}"),
                "X-IDENTITY-HEADER",
                hdr.to_string(),
            )
        }
        _ => (
            format!("{IMDS_TOKEN_ENDPOINT}?api-version=2018-02-01&resource={enc_res}{client_q}"),
            "Metadata",
            String::from("true"),
        ),
    };

    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let req = HyperRequest::builder()
        .method("GET")
        .uri(&url)
        .header("accept", "application/json")
        .header(auth_header_name, auth_header_val)
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("failed to construct managed identity request: {e}"))?;

    let resp = tokio::time::timeout(Duration::from_secs(10), client.request(req))
        .await
        .map_err(|_| String::from("managed identity token request timed out"))?
        .map_err(|e| format!("managed identity token request failed: {e}"))?;

    let status = resp.status().as_u16();
    let body = Limited::new(resp.into_body(), MAX_TOKEN_BODY_BYTES)
        .collect()
        .await
        .map_err(|e| format!("failed to read managed identity token response: {e}"))?
        .to_bytes();
    if status != 200 {
        return Err(format!("managed identity endpoint returned HTTP {status}"));
    }
    let doc: Value = serde_json::from_slice(&body)
        .map_err(|e| format!("invalid managed identity token JSON: {e}"))?;
    let token = doc
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| String::from("managed identity response missing access_token"))?;
    let expires_on_unix = parse_expires_on(&doc, now_unix_secs());
    Ok(CachedToken {
        access_token: token.to_string(),
        expires_on_unix,
    })
}

impl AzureTokenProvider for ManagedIdentityTokenProvider {
    fn acquire_token<'a>(&'a self, resource: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        let cfg = self.config.clone();
        let cache = Arc::clone(&self.cache);
        let res_owned = resource.trim().to_string();
        Box::pin(async move {
            if res_owned.is_empty() {
                return Ok(None);
            }
            let now = now_unix_secs();
            {
                let guard = cache.lock().await;
                if let Some(entry) = guard.get(&res_owned) {
                    if entry.expires_on_unix > now.saturating_add(TOKEN_REFRESH_MARGIN_SECS) {
                        return Ok(Some(entry.access_token.clone()));
                    }
                }
            }
            let fresh = fetch_mi_token(&cfg, &res_owned).await?;
            let tok = fresh.access_token.clone();
            let mut guard = cache.lock().await;
            guard.insert(res_owned, fresh);
            Ok(Some(tok))
        })
    }
}

/// Resolves a token provider from explicit bearer env override or Azure Managed Identity.
#[must_use]
pub fn default_hub_token_provider() -> Arc<dyn AzureTokenProvider> {
    if let Ok(tok) = std::env::var("FDAI_AGENT_HUB_BEARER_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Arc::new(StaticTokenProvider::new(trimmed));
        }
    }
    Arc::new(ManagedIdentityTokenProvider::from_env())
}

/// Resolves an ARM token provider from explicit bearer env override or Azure Managed Identity.
#[must_use]
pub fn default_arm_token_provider() -> Arc<dyn AzureTokenProvider> {
    if let Ok(tok) = std::env::var("FDAI_AGENT_ARM_BEARER_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Arc::new(StaticTokenProvider::new(trimmed));
        }
    }
    Arc::new(ManagedIdentityTokenProvider::from_env())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_encodes_resource_uri_safely() {
        assert_eq!(
            url_encode_query_value("api://00000000-0000-4000-8000-000000000001"),
            "api%3A%2F%2F00000000-0000-4000-8000-000000000001"
        );
        assert_eq!(
            url_encode_query_value("https://management.azure.com/"),
            "https%3A%2F%2Fmanagement.azure.com%2F"
        );
    }

    #[test]
    fn parse_expires_on_accepts_numeric_and_string_epochs() {
        assert_eq!(parse_expires_on(&serde_json::json!({"expires_on": "1900000000"}), 100), 1900000000);
        assert_eq!(parse_expires_on(&serde_json::json!({"expires_in": "3600"}), 100), 3700);
    }
}
