pub mod auth;
pub mod axum_server;
pub mod console_routes;
pub mod hub_security;
pub mod hybrid_ocr;
pub mod installation_entitlement_transport;
pub mod live_infra;
pub mod local_ocr;
pub mod local_ocr_boxed;
pub mod release_key_serial;
pub mod service_bootstrap;
pub mod state_store;

pub use axum;
pub use base64;
pub use fdai_pdf_extract;
pub use fdai_table_vision;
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
pub use fdai_contracts::http_compat::Router as CompatRouter;
pub use fdai_domain_core::causal_ontology;
pub use fdai_adapter_cloud::{
    derive_prompt_cache_key, llm_governor, model_provisioning, model_routing_policy,
    prompt_cache_runtime_stats, to_canonical_sorted_json, AzureOpenAiConfig, ChatHistoryMessage,
    KeylessAzureAdapter,
};
pub use auth::{AuthError, AuthMode, EntraJwtConfig, LocalAzureCliProfile, OperatorAuthenticator, OperatorPrincipal, OperatorPrincipalKind, OperatorRole, VerifiedHubPrincipal, VerifiedOperatorIdentity, APPROVAL_ROLES, CONTRIBUTOR_ROLES, READER_ROLES};
pub use axum_server::{build_axum_router, build_axum_router_with_routes, build_axum_router_with_store, format_utc_rfc3339_now, serve_axum_http, serve_axum_http_with_routes, ServerRuntimeConfig};
pub use hub_security::{check_metrics_bearer, check_trusted_host, constant_time_eq_str, enforce_hub_remote_auth, log_structured_hub_event, resolve_or_generate_correlation_id, HostCheckOutcome, HubPgLedger, HubRemotePolicy};
pub use live_infra::LiveInfraHandle;
pub use local_ocr::{
    available_languages as local_ocr_available_languages, normalize_ocr_provider_id,
    probe_local_rust_ocr, probe_local_rust_ocr_cached, run_local_ocr_isolated, LocalOcrConfig,
    LocalOcrLine, LocalOcrReadiness, ENGINE_RUST_TESSERACT, PROVIDER_LOCAL_RUST,
};
pub use service_bootstrap::{build_migrated_routes_router, json_no_store, run_standard_service_main};
pub use state_store::{IdempotencyOutcome, LiveStreamEvent, RuntimeStateStore};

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
