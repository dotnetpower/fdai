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
