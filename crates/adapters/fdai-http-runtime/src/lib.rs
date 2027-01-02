// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/// Keeps every line that this crate prints to stderr in the operation log of the service.
macro_rules! eprintln {
    ($($arg:tt)*) => { $crate::log_line!($($arg)*) };
}

pub mod access_limits;
pub mod aks_access;
pub mod alert_desks;
pub mod auth;
pub mod axum_server;
pub mod console_routes;
pub mod event_seal;
pub mod health_code;
pub mod host_guard;
pub mod hub_jobs;
pub mod hub_pg_auth;
pub mod hub_security;
pub mod hybrid_ocr;
pub mod image_signature;
pub mod incident_interventions;
pub mod installation_entitlement_transport;
pub mod live_infra;
pub mod local_ocr;
pub mod local_ocr_boxed;
pub mod mcp_client;
mod measured_claims;
mod operator_state_sql;
pub use operator_state_sql::{approval_queue_state_sql, APPROVAL_QUEUE_STATE_KEY};
pub mod outbound_paths;
pub mod registry_image;
pub mod release_key_serial;
pub mod monitoring_settings;
pub mod normal_work;
pub mod rule_switch;
pub mod runtime_settings_store;
pub mod service_bootstrap;
pub mod service_log;
pub mod state_store;
pub mod telegram_api;

pub use axum;
pub use base64;
pub use fdai_pdf_extract;
pub use fdai_table_vision;
pub use flate2;
pub use futures_util;
pub use http_body_util;
pub use hyper;
pub use hyper_rustls;
pub use hyper_util;
pub use fdai_adapter_postgres as pg_adapter;
pub use ring;
pub use serde;
pub use serde_json;
pub use subtle;
pub use tokio;
pub use fdai_domain_core::causal_ontology;
pub use fdai_adapter_cloud::{
    derive_prompt_cache_key, llm_governor, model_provisioning, model_routing_policy,
    prompt_cache_runtime_stats, to_canonical_sorted_json, AzureOpenAiConfig, ChatHistoryMessage,
    KeylessAzureAdapter,
};
pub use auth::{AuthError, AuthMode, EntraJwtConfig, LocalAzureCliProfile, OperatorAuthenticator, OperatorPrincipal, OperatorPrincipalKind, OperatorRole, VerifiedHubPrincipal, VerifiedOperatorIdentity, APPROVAL_ROLES, CONTRIBUTOR_ROLES, OWNER_ROLES, READER_ROLES};
pub use axum_server::{build_axum_router, build_axum_router_with_routes, build_axum_router_with_routes_and_guard, build_axum_router_with_store, build_axum_router_with_store_and_infra, format_utc_rfc3339, format_utc_rfc3339_now, is_scheduled_report, SCHEDULED_QUESTION, SCHEDULED_REPORT, serve_axum_http, serve_axum_http_with_routes, serve_axum_http_with_routes_and_guard, RouteGuard, ServerRuntimeConfig};
pub use hub_security::{check_metrics_bearer, check_trusted_host, constant_time_eq_str, enforce_hub_remote_auth, log_structured_hub_event, resolve_or_generate_correlation_id, HostCheckOutcome, HubPgLedger, HubRemotePolicy, HubStorageMetrics, PgAuditArchiveRow, PgCasOutcome};
pub use live_infra::LiveInfraHandle;
pub use local_ocr::{
    available_languages as local_ocr_available_languages, normalize_ocr_provider_id,
    probe_local_rust_ocr, probe_local_rust_ocr_cached, run_local_ocr_isolated, LocalOcrConfig,
    LocalOcrLine, LocalOcrReadiness, ENGINE_RUST_TESSERACT, PROVIDER_LOCAL_RUST,
};
pub use service_bootstrap::{json_no_store, run_guarded_service_main, run_standard_service_main};
pub use state_store::{LiveStreamEvent, RuntimeStateStore};

/// Shared TLS-capable HTTP/HTTPS connector for internal service-to-service traffic
/// (supports plain `http://` on loopback/AKS ClusterIP and `https://` on ACA internal TLS / Private Link).
pub type ServiceHttpConnector =
    hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>;

/// Builds a pooled `hyper` client capable of both `http://` (loopback / AKS ClusterIP)
/// and `https://` (ACA internal TLS `https://<app>.internal.<env>` / Private Link) with WebPKI roots.
#[must_use]
pub fn build_service_http_client<B>(
    connect_timeout: std::time::Duration,
    pool_max_idle_per_host: usize,
    pool_idle_timeout: std::time::Duration,
) -> hyper_util::client::legacy::Client<ServiceHttpConnector, B>
where
    B: hyper::body::Body + Send,
    B::Data: Send,
{
    let mut http = hyper_util::client::legacy::connect::HttpConnector::new();
    http.enforce_http(false);
    http.set_connect_timeout(Some(connect_timeout));
    http.set_nodelay(true);
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .wrap_connector(http);
    hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
        .pool_max_idle_per_host(pool_max_idle_per_host)
        .pool_idle_timeout(pool_idle_timeout)
        .build(connector)
}

/// Builds an `https://`-only client. `ca_pem` adds private CA certificates; without
/// `trust_public_roots` they are the only ones that it trusts.
pub fn build_private_https_client<B>(
    ca_pem: Option<&[u8]>,
    trust_public_roots: bool,
) -> Result<hyper_util::client::legacy::Client<ServiceHttpConnector, B>, String>
where
    B: hyper::body::Body + Send,
    B::Data: Send,
{
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_tls_config(pg_adapter::tls_client_config(ca_pem, trust_public_roots)?)
        .https_only()
        .enable_http1()
        .build();
    Ok(hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new()).build(connector))
}

/// Returns `true` when the request's `Accept-Encoding` header allows `gzip` (q > 0).
#[must_use]
pub fn accepts_gzip(headers: &axum::http::HeaderMap) -> bool {
    headers.get_all(axum::http::header::ACCEPT_ENCODING).iter().any(|hv| {
        let Ok(raw) = hv.to_str() else { return false; };
        raw.split(',').any(|item| {
            let mut parts = item.split(';');
            let coding = parts.next().unwrap_or("").trim();
            if !coding.eq_ignore_ascii_case("gzip") && !coding.eq_ignore_ascii_case("x-gzip") {
                return false;
            }
            for param in parts {
                if let Some((k, v)) = param.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("q") {
                        if let Ok(q) = v.trim().parse::<f32>() {
                            return q > 0.0;
                        }
                    }
                }
            }
            true
        })
    })
}

/// Compresses `raw` with fast gzip (`flate2::Compression::fast()`), returning `Some`
/// only when the compressed payload is strictly smaller than `raw`.
#[must_use]
pub fn gzip_bytes(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    let mut enc = flate2::write::GzEncoder::new(Vec::with_capacity(raw.len() / 2), flate2::Compression::fast());
    enc.write_all(raw).ok()?;
    let gz = enc.finish().ok()?;
    if gz.len() < raw.len() {
        Some(gz)
    } else {
        None
    }
}

/// Decompresses a gzip payload while strictly bounding decoded output to `max_bytes`.
pub fn gunzip_bytes_bounded(raw: &[u8], max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    use std::io::Read as _;
    let dec = flate2::read::GzDecoder::new(raw);
    let mut out = Vec::new();
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    dec.take(limit)
        .read_to_end(&mut out)
        .map_err(|_| "gzip_decode_failed")?;
    if out.len() > max_bytes {
        return Err("gzip_response_too_large");
    }
    Ok(out)
}

#[cfg(test)]
mod service_http_client_tests {
    use super::*;
    use http_body_util::Full;
    use hyper::body::Bytes;

    #[tokio::test]
    async fn service_http_client_supports_http_and_accepts_https_scheme() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let app = axum::Router::new().route(
            "/healthz",
            axum::routing::get(|| async { axum::Json(serde_json::json!({"ok": true})) }),
        );
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = build_service_http_client::<Full<Bytes>>(
            std::time::Duration::from_millis(500),
            4,
            std::time::Duration::from_secs(10),
        );
        let req = hyper::Request::builder()
            .method("GET")
            .uri(format!("http://{addr}/healthz"))
            .body(Full::new(Bytes::new()))
            .expect("http req");
        let resp = client.request(req).await.expect("http loopback request");
        assert_eq!(resp.status().as_u16(), 200);

        // HTTPS to an unlistening loopback port must fail at TCP connect, NOT with "scheme is not http".
        let https_req = hyper::Request::builder()
            .method("GET")
            .uri(format!("https://{addr}/healthz"))
            .body(Full::new(Bytes::new()))
            .expect("https req");
        let err = client
            .request(https_req)
            .await
            .expect_err("plain http listener cannot speak TLS");
        let err_msg = format!("{err:?}");
        assert!(
            !err_msg.contains("scheme is not http"),
            "HTTPS scheme was rejected by plain HttpConnector: {err_msg}"
        );
        srv.abort();
    }
}
