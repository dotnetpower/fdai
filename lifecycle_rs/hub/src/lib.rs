pub mod migrated;
pub mod customer_enrollment;
pub mod customer_installation_release;
pub mod issuer_carrier;
pub mod hub_bootstrap;
pub mod hub_bootstrap_exec;
pub mod hub_bootstrap_naming;
pub mod hub_bootstrap_permissions;
pub mod hub_bootstrap_whitelist;
pub mod hub_bootstrap_validation;
pub mod hub_catalog;
pub mod hub_edition_routes;
pub mod hub_routes;
pub mod hub_state;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("hub"),
        entrypoint: String::from("fdai-hub"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    migrated::build_migrated_router()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_bootstrap(hub_bootstrap::BootstrapDefaults::from_env())
}

pub fn build_service_axum_routes_with_bootstrap(
    defaults: hub_bootstrap::BootstrapDefaults,
) -> fdai_http_runtime::axum::Router {
    hub_routes::build_lifecycle_hub_router_with_bootstrap(defaults)
        .merge(fdai_http_runtime::build_migrated_routes_router(build_service_http_router))
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("hub") }


#[must_use]
pub fn build_migrated_service_router() -> fdai_contracts::http_compat::Router {
    migrated::build_migrated_router()
}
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
