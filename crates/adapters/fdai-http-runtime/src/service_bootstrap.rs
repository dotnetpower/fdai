//! Canonical service bootstrap runner and security-hardened `json_no_store` response helper.
//!
//! Single SSOT shared by FDAI Axum services (`operator-service`, `release-hub`, `agent`, `manager`,
//! `document-ingestion-api`, `document-processing-worker`, `isolated-executor`,
//! `system-knowledge-service`) and console/control-plane JSON API domains.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    axum_server::{serve_axum_http_with_routes_and_guard, RouteGuard, ServerRuntimeConfig},
    CompatRouter, OperatorAuthenticator,
};

/// Returns a JSON HTTP response hardened with non-cacheable, clickjacking-resistant,
/// MIME-sniff-resistant, and authorization-scoped security headers.
#[must_use]
pub fn json_no_store(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
            (
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            ),
            (header::VARY, HeaderValue::from_static("Authorization")),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
            ),
        ],
        Json(payload),
    )
        .into_response()
}

/// Builds the canonical `/migrated/routes` diagnostic route shared by all FDAI Axum services,
/// returning `{ "bindings": N, "routes": [...] }` with the complete `json_no_store` header suite.
#[must_use]
pub fn build_migrated_routes_router(build_router: fn() -> CompatRouter) -> Router {
    Router::new().route(
        "/migrated/routes",
        get(move || async move {
            let r = build_router();
            let routes: Vec<Value> = r
                .routes
                .iter()
                .map(|(p, ms)| json!({"path": p, "methods": ms}))
                .collect();
            json_no_store(
                StatusCode::OK,
                json!({
                    "bindings": r.total_method_bindings(),
                    "routes": routes,
                }),
            )
        }),
    )
}

/// Canonical entry routine for standard FDAI Axum HTTP microservices.
///
/// Validates the service descriptor, handles `--check` / `--self-test` probes identically
/// across all services, and runs the configured Axum HTTP server.
pub async fn run_standard_service_main(
    desc: fdai_contracts::ServiceDescriptor,
    health: Vec<u8>,
    router: CompatRouter,
    service_routes: Router,
    default_service_name: &'static str,
    default_port: u16,
    require_auth: bool,
) {
    run_guarded_service_main(
        desc,
        health,
        router,
        service_routes,
        default_service_name,
        default_port,
        require_auth,
        None,
    )
    .await;
}

/// [`run_standard_service_main`] with a [`RouteGuard`] applied to the generic dispatcher, for
/// services that restrict which built-in console routes they serve.
#[allow(clippy::too_many_arguments)]
pub async fn run_guarded_service_main(
    desc: fdai_contracts::ServiceDescriptor,
    health: Vec<u8>,
    router: CompatRouter,
    service_routes: Router,
    default_service_name: &'static str,
    default_port: u16,
    require_auth: bool,
    route_guard: Option<RouteGuard>,
) {
    if desc.validate().is_err() {
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--check" || a == "--self-test") {
        let auth_mode = OperatorAuthenticator::from_env()
            .map(|a| a.mode_label())
            .unwrap_or("config-error");
        println!(
            "SERVICE_READY service={} runtime=axum-0.8 auth={} health_bytes={} routes={}",
            desc.service_id,
            auth_mode,
            health.len(),
            router.total_method_bindings()
        );
        return;
    }
    let cfg = ServerRuntimeConfig::from_env_and_args(
        default_service_name,
        default_port,
        require_auth,
        &args,
    );
    if let Err(err) =
        serve_axum_http_with_routes_and_guard(cfg, router, service_routes, route_guard).await
    {
        eprintln!("axum server error ({}): {err}", desc.service_id);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_no_store_sets_complete_security_header_suite() {
        let resp = json_no_store(StatusCode::OK, serde_json::json!({"ok": true}));
        assert_eq!(resp.status(), StatusCode::OK);
        let h = resp.headers();
        assert_eq!(h.get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()), Some("no-store"));
        assert_eq!(h.get(header::X_CONTENT_TYPE_OPTIONS).and_then(|v| v.to_str().ok()), Some("nosniff"));
        assert_eq!(h.get(header::X_FRAME_OPTIONS).and_then(|v| v.to_str().ok()), Some("DENY"));
        assert_eq!(h.get(header::REFERRER_POLICY).and_then(|v| v.to_str().ok()), Some("no-referrer"));
        assert_eq!(h.get(header::VARY).and_then(|v| v.to_str().ok()), Some("Authorization"));
        assert_eq!(
            h.get(header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()),
            Some("default-src 'none'; frame-ancestors 'none'")
        );
    }

    #[test]
    fn build_migrated_routes_router_constructs_cleanly() {
        let _router = build_migrated_routes_router(CompatRouter::new);
    }
}
