pub mod aks_observer_provisioning;
pub mod azure_verify_ops;
pub mod migrated;
pub mod ops;
pub mod provision_azure;
pub mod sse_guard;
pub mod strangler_oracle;
pub mod supply_chain_ops;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("fdai-deployment-cli"),
        entrypoint: String::from("fdai-deployment-cli"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    let prov_state = aks_observer_provisioning::ProvisioningRouteState::from_env();
    fdai_http_runtime::axum::Router::new()
        .route(
            "/migrated/routes",
            fdai_http_runtime::axum::routing::get(|| async {
                let r = build_service_http_router();
                let routes: Vec<fdai_http_runtime::serde_json::Value> = r
                    .routes
                    .iter()
                    .map(|(p, ms)| fdai_http_runtime::serde_json::json!({"path": p, "methods": ms}))
                    .collect();
                fdai_http_runtime::axum::Json(fdai_http_runtime::serde_json::json!({
                    "bindings": r.total_method_bindings(),
                    "routes": routes
                }))
            }),
        )
        .merge(
            aks_observer_provisioning::build_provisioning_aks_observer_routes(prov_state),
        )
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("fdai-deployment-cli") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let _ = build_service_http_router();
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }
}
