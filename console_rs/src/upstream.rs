// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust upstream HTTP client for services_rs/operator-service (:8010).
//! Preserves fail-closed and not-measured semantics (never fabricates 0 when offline).

use fdai_http_runtime::{build_service_http_client, ServiceHttpConnector};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const UPSTREAM_LOOPBACK_CONNECT_TIMEOUT_MS: u64 = 300;
const UPSTREAM_REMOTE_CONNECT_TIMEOUT_MS: u64 = 1_500;
const UPSTREAM_REQUEST_TIMEOUT_MS: u64 = 5_000;
const UPSTREAM_BODY_TIMEOUT_MS: u64 = 5_000;
const MAX_UPSTREAM_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const UPSTREAM_UNREACHABLE_BACKOFF_MS: u64 = 5_000;
const UPSTREAM_FAILURE_THRESHOLD: u64 = 2;
const UPSTREAM_POOL_MAX_IDLE_PER_HOST: usize = 32;
const UPSTREAM_POOL_IDLE_TIMEOUT_SECS: u64 = 90;
const LOCAL_CLI_PROBE_TIMEOUT_MS: u64 = 1_500;
const LOCAL_CLI_PROBE_BACKOFF_MS: u64 = 5_000;
const LOCAL_SESSION_HEADER: &str = "x-fdai-local-session";

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns true strictly for loopback HTTP origins (`127.0.0.1`, `localhost`, `::1`).
/// Non-loopback/remote upstreams MUST never request or reuse local Azure CLI sessions.
pub(crate) fn is_loopback_base_url(base_url: &str) -> bool {
    let Ok(uri) = base_url.trim().parse::<Uri>() else {
        return false;
    };
    if uri.scheme_str() != Some("http") {
        return false;
    }
    matches!(
        uri.host().map(|h| h.to_ascii_lowercase()).as_deref(),
        Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("::1")
    )
}

#[derive(Clone)]
pub struct UpstreamClient {
    base_url: String,
    http: Client<ServiceHttpConnector, Full<Bytes>>,
    unreachable_until_ms: Arc<AtomicU64>,
    consecutive_failures: Arc<AtomicU64>,
    local_cli_session: Arc<RwLock<Option<String>>>,
    local_cli_probe_backoff_until_ms: Arc<AtomicU64>,
}

#[derive(Debug, Clone)]
pub struct UpstreamOutcome {
    pub reachable: bool,
    pub status: u16,
    pub payload: Option<Value>,
}

impl UpstreamClient {
    pub fn new(base_url: String) -> Self {
        let trimmed = base_url.trim_end_matches('/').to_string();
        let default_connect_ms = if is_loopback_base_url(&trimmed) {
            UPSTREAM_LOOPBACK_CONNECT_TIMEOUT_MS
        } else {
            UPSTREAM_REMOTE_CONNECT_TIMEOUT_MS
        };
        let connect_ms = std::env::var("FDAI_UPSTREAM_CONNECT_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| (50..=10_000).contains(&ms))
            .unwrap_or(default_connect_ms);
        let http = build_service_http_client(
            Duration::from_millis(connect_ms),
            UPSTREAM_POOL_MAX_IDLE_PER_HOST,
            Duration::from_secs(UPSTREAM_POOL_IDLE_TIMEOUT_SECS),
        );
        Self {
            base_url: trimmed,
            http,
            unreachable_until_ms: Arc::new(AtomicU64::new(0)),
            consecutive_failures: Arc::new(AtomicU64::new(0)),
            local_cli_session: Arc::new(RwLock::new(None)),
            local_cli_probe_backoff_until_ms: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    async fn fetch_local_cli_session(&self, force_refresh: bool) -> Option<String> {
        if !is_loopback_base_url(&self.base_url) {
            return None;
        }
        if !force_refresh {
            if let Some(cached) = self.local_cli_session.read().await.clone() {
                return Some(cached);
            }
            if self
                .local_cli_probe_backoff_until_ms
                .load(Ordering::Relaxed)
                > now_epoch_ms()
            {
                return None;
            }
        } else {
            *self.local_cli_session.write().await = None;
        }

        let probe_url = format!("{}/local-auth/me", self.base_url);
        let Ok(uri) = probe_url.parse::<Uri>() else {
            return None;
        };
        let Ok(req) = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header("accept", "application/json")
            .body(Full::new(Bytes::new()))
        else {
            return None;
        };

        let resp = match tokio::time::timeout(
            Duration::from_millis(LOCAL_CLI_PROBE_TIMEOUT_MS),
            self.http.request(req),
        )
        .await
        {
            Ok(Ok(r)) => r,
            _ => {
                self.local_cli_probe_backoff_until_ms.store(
                    now_epoch_ms().saturating_add(LOCAL_CLI_PROBE_BACKOFF_MS),
                    Ordering::Relaxed,
                );
                return None;
            }
        };

        if resp.status().as_u16() == 200 {
            if let Some(tok) = resp
                .headers()
                .get(LOCAL_SESSION_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let owned = tok.to_string();
                *self.local_cli_session.write().await = Some(owned.clone());
                self.local_cli_probe_backoff_until_ms
                    .store(0, Ordering::Relaxed);
                return Some(owned);
            }
        }

        self.local_cli_probe_backoff_until_ms.store(
            now_epoch_ms().saturating_add(LOCAL_CLI_PROBE_BACKOFF_MS),
            Ordering::Relaxed,
        );
        None
    }

    /// Resolves the effective `Authorization` header for an upstream call.
    /// Explicit caller credentials always win; only loopback dev upstreams with
    /// `LocalAzureCli` enabled (`/local-auth/me`) auto-bind the local CLI session.
    pub async fn resolve_effective_auth(&self, auth_header: Option<&str>) -> Option<String> {
        if let Some(explicit) = auth_header.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(explicit.to_string());
        }
        self.fetch_local_cli_session(false)
            .await
            .map(|tok| format!("Bearer {tok}"))
    }

    pub async fn get_json(
        &self,
        path_and_query: &str,
        auth_header: Option<&str>,
    ) -> UpstreamOutcome {
        self.request_json(Method::GET, path_and_query, None, auth_header)
            .await
    }

    pub async fn get_json_with_headers(
        &self,
        path_and_query: &str,
        auth_header: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> UpstreamOutcome {
        self.request_json_with_headers(Method::GET, path_and_query, None, auth_header, extra_headers)
            .await
    }

    pub async fn post_json(
        &self,
        path_and_query: &str,
        body: Value,
        auth_header: Option<&str>,
    ) -> UpstreamOutcome {
        self.request_json_with_headers(Method::POST, path_and_query, Some(body), auth_header, &[])
            .await
    }

    pub async fn post_json_with_headers(
        &self,
        path_and_query: &str,
        body: Value,
        auth_header: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> UpstreamOutcome {
        self.request_json_with_headers(
            Method::POST,
            path_and_query,
            Some(body),
            auth_header,
            extra_headers,
        )
        .await
    }

    pub async fn patch_json(
        &self,
        path_and_query: &str,
        body: Value,
        auth_header: Option<&str>,
    ) -> UpstreamOutcome {
        self.request_json_with_headers(Method::PATCH, path_and_query, Some(body), auth_header, &[])
            .await
    }

    pub async fn delete_with_headers(
        &self,
        path_and_query: &str,
        auth_header: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> UpstreamOutcome {
        self.request_json_with_headers(Method::DELETE, path_and_query, None, auth_header, extra_headers)
            .await
    }

    async fn request_json(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Value>,
        auth_header: Option<&str>,
    ) -> UpstreamOutcome {
        self.request_json_with_headers(method, path_and_query, body, auth_header, &[])
            .await
    }

    async fn request_json_with_headers(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Value>,
        auth_header: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> UpstreamOutcome {
        let now_ms = now_epoch_ms();
        let backoff_until = self.unreachable_until_ms.load(Ordering::Relaxed);
        if backoff_until > now_ms {
            return UpstreamOutcome {
                reachable: false,
                status: 0,
                payload: None,
            };
        }
        let normalized = if path_and_query.starts_with('/') {
            path_and_query.to_string()
        } else {
            format!("/{path_and_query}")
        };
        let full_url = format!("{}{}", self.base_url, normalized);
        let Ok(uri) = full_url.parse::<Uri>() else {
            return UpstreamOutcome {
                reachable: false,
                status: 0,
                payload: None,
            };
        };

        let bytes = match body {
            Some(v) => Bytes::from(v.to_string()),
            None => Bytes::new(),
        };

        let explicit_auth = auth_header
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let used_auto_local_cli = explicit_auth.is_none();
        let effective_auth = match explicit_auth {
            Some(a) => Some(a),
            None => self
                .fetch_local_cli_session(false)
                .await
                .map(|tok| format!("Bearer {tok}")),
        };

        let first = self
            .send_once(
                method.clone(),
                uri.clone(),
                bytes.clone(),
                effective_auth.as_deref(),
                extra_headers,
            )
            .await;

        if first.reachable && first.status == 401 && used_auto_local_cli {
            if let Some(refreshed) = self.fetch_local_cli_session(true).await {
                let refreshed_hdr = format!("Bearer {refreshed}");
                if effective_auth.as_deref() != Some(refreshed_hdr.as_str()) {
                    return self
                        .send_once(method, uri, bytes, Some(&refreshed_hdr), extra_headers)
                        .await;
                }
            }
        }
        first
    }

    async fn send_once(
        &self,
        method: Method,
        uri: Uri,
        bytes: Bytes,
        auth_header: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> UpstreamOutcome {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("accept", "application/json");
        if !bytes.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        if let Some(auth) = auth_header {
            if !auth.trim().is_empty() {
                builder = builder.header("authorization", auth);
            }
        }
        for (hk, hv) in extra_headers {
            if !hk.trim().is_empty() && !hv.trim().is_empty() {
                builder = builder.header(*hk, *hv);
            }
        }
        let Ok(req) = builder.body(Full::new(bytes)) else {
            return UpstreamOutcome {
                reachable: false,
                status: 0,
                payload: None,
            };
        };

        let Ok(Ok(resp)) = tokio::time::timeout(
            Duration::from_millis(UPSTREAM_REQUEST_TIMEOUT_MS),
            self.http.request(req),
        )
        .await
        else {
            let fails = self.consecutive_failures.fetch_add(1, Ordering::Relaxed) + 1;
            if fails >= UPSTREAM_FAILURE_THRESHOLD {
                self.unreachable_until_ms.store(
                    now_epoch_ms().saturating_add(UPSTREAM_UNREACHABLE_BACKOFF_MS),
                    Ordering::Relaxed,
                );
            }
            return UpstreamOutcome {
                reachable: false,
                status: 0,
                payload: None,
            };
        };
        self.consecutive_failures.store(0, Ordering::Relaxed);
        self.unreachable_until_ms.store(0, Ordering::Relaxed);

        let status = resp.status().as_u16();
        let Ok(Ok(collected)) = tokio::time::timeout(
            Duration::from_millis(UPSTREAM_BODY_TIMEOUT_MS),
            Limited::new(resp.into_body(), MAX_UPSTREAM_RESPONSE_BYTES).collect(),
        )
        .await
        else {
            return UpstreamOutcome {
                reachable: true,
                status,
                payload: None,
            };
        };
        let raw = collected.to_bytes();
        let payload = serde_json::from_slice::<Value>(&raw).ok();
        // The Operator refuses sources outside the installed edition with 403. Report those as an
        // absent source: a 401/403 outcome means "sign in again" and disables database fallbacks.
        let edition_refusal = status == 403
            && payload.as_ref().and_then(|p| p.get("error")).and_then(Value::as_str)
                == Some("stencil_panel_disabled");
        UpstreamOutcome {
            reachable: true,
            status: if edition_refusal { 404 } else { status },
            payload,
        }
    }

    pub fn not_measured_envelope(&self, domain: &str, endpoint: &str, reason: &str) -> Value {
        self.not_measured_with_status(domain, endpoint, 0, reason)
    }

    pub fn not_measured_with_status(
        &self,
        domain: &str,
        endpoint: &str,
        upstream_status: u16,
        reason: &str,
    ) -> Value {
        json!({
            "source": "console-v1-rust",
            "domain": domain,
            "endpoint": endpoint,
            "measurement_state": "not-measured",
            "upstream_status": upstream_status,
            "upstream_url": self.base_url,
            "reason": reason,
            "data": Value::Null
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::Router;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn loopback_base_url_allows_only_local_http_hosts() {
        assert!(is_loopback_base_url("http://127.0.0.1:8010"));
        assert!(is_loopback_base_url("http://localhost:8010"));
        assert!(is_loopback_base_url("http://[::1]:8010"));
        assert!(!is_loopback_base_url("https://127.0.0.1:8010"));
        assert!(!is_loopback_base_url("http://localhost.evil.example:8010"));
        assert!(!is_loopback_base_url("http://10.0.0.5:8010"));
        assert!(!is_loopback_base_url("https://operator.fdai.internal"));
    }

    #[tokio::test]
    async fn edition_refusal_is_an_absent_source_while_other_403s_stay_auth_errors() {
        let app = Router::new()
            .route(
                "/hil-queue",
                get(|| async {
                    (StatusCode::FORBIDDEN, r#"{"error":"stencil_panel_disabled","panel":"hil-queue"}"#)
                }),
            )
            .route("/audit", get(|| async { (StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let client = UpstreamClient::new(base);
        assert_eq!(client.get_json("/hil-queue", Some("Bearer t")).await.status, 404);
        assert_eq!(client.get_json("/audit", Some("Bearer t")).await.status, 403);
        server.abort();
    }

    #[tokio::test]
    async fn loopback_upstream_auto_binds_and_refreshes_local_azure_cli_session() {
        let token = Arc::new(RwLock::new(String::from("az-cli-session-token-v1")));
        let me_calls = Arc::new(AtomicUsize::new(0));
        let token_me = Arc::clone(&token);
        let me_calls_h = Arc::clone(&me_calls);
        let token_kpi = Arc::clone(&token);

        let app = Router::new()
            .route(
                "/local-auth/me",
                get(move || {
                    let token_me = Arc::clone(&token_me);
                    let me_calls_h = Arc::clone(&me_calls_h);
                    async move {
                        me_calls_h.fetch_add(1, Ordering::SeqCst);
                        let tok = token_me.read().await.clone();
                        (
                            StatusCode::OK,
                            [(LOCAL_SESSION_HEADER, tok)],
                            axum::Json(
                                json!({"username": "dev@example.com", "source": "azure-cli"}),
                            ),
                        )
                    }
                }),
            )
            .route(
                "/kpi",
                get(move |headers: HeaderMap| {
                    let token_kpi = Arc::clone(&token_kpi);
                    async move {
                        let expected = format!("Bearer {}", token_kpi.read().await);
                        let got = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if got == expected {
                            (StatusCode::OK, axum::Json(json!({"status": "ok"}))).into_response()
                        } else {
                            (
                                StatusCode::UNAUTHORIZED,
                                axum::Json(json!({"error": "unauth"})),
                            )
                                .into_response()
                        }
                    }
                }),
            )
            .with_state(());

        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            panic!("loopback test listener bind failed");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("loopback test listener local_addr failed");
        };
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = UpstreamClient::new(format!("http://{addr}"));
        let r1 = client.get_json("/kpi", None).await;
        assert!(r1.reachable);
        assert_eq!(r1.status, 200);
        assert_eq!(me_calls.load(Ordering::SeqCst), 1);

        // Cached token reused without extra /local-auth/me round-trip
        let r2 = client.get_json("/kpi", None).await;
        assert_eq!(r2.status, 200);
        assert_eq!(me_calls.load(Ordering::SeqCst), 1);

        // Simulate operator-service restart rotating the CSPRNG session token -> auto-refresh on 401
        *token.write().await = String::from("az-cli-session-token-v2");
        let r3 = client.get_json("/kpi", None).await;
        assert_eq!(r3.status, 200);
        assert_eq!(me_calls.load(Ordering::SeqCst), 2);
    }
}
