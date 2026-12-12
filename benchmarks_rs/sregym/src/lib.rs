pub mod chaos_resilience_bench;
pub use fdai_leaderboard_kit::sregym_runner as driver;
pub mod migrated;
pub mod sse_guard;
pub mod strangler_oracle;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("sregym"),
        entrypoint: String::from("fdai-sregym"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("sregym") }


