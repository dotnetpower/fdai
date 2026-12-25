mod execution_entitlement;
pub mod executor_gateway;
pub mod migrated;
mod provider;
mod store;
#[cfg(test)]
#[path = "../../core-control-plane/src/test_database.rs"]
mod test_database;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("isolated-executor"),
        entrypoint: String::from("fdai-isolated-executor"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: true,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    let executor_state = executor_gateway::IsolatedExecutorState::from_env();
    fdai_http_runtime::build_migrated_routes_router(build_service_http_router)
        .merge(executor_gateway::build_isolated_executor_routes(executor_state))
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("isolated-executor") }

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
