// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

pub mod aca_executor;
pub mod agent_runtime;
pub mod azure_auth;
pub mod enroll_cli;
pub mod executor;
pub mod fs_atomic;
pub mod journal;
pub mod k8s_api;
pub mod lifecycle_commands;
pub mod key_store;
pub mod plan_verifier;
pub mod reconcile_cli;
pub mod reconciler;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("agent"),
        entrypoint: String::from("fdai-agent"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    fdai_http_runtime::axum::Router::new()
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("agent") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }
}
