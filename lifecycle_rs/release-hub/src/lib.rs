pub mod migrated;
mod customer_installations;
pub use customer_installations::migrate as migrate_customer_installations;
pub mod hub_blob_store;
pub mod hub_downloads;
pub mod hub_downloads_index;
pub mod hub_routes;
pub mod hub_state;
pub mod hub_stencil_routes;
mod key_serial;
mod storage_http;
mod storage_installations;
pub mod stencils;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("release-hub"),
        entrypoint: String::from("fdai-release-hub"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    migrated::build_migrated_router()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    hub_routes::build_release_hub_router()
        .merge(fdai_http_runtime::build_migrated_routes_router(build_service_http_router))
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("release-hub") }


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
