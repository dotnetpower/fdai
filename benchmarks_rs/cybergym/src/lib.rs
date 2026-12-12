pub mod iac_security_bench;
pub mod xpia_defense_bench;
pub use fdai_leaderboard_kit::cybergym_runner as driver;
pub mod migrated;
pub mod directed_fuzz_bridge;
pub mod sse_guard;
pub mod strangler_oracle;
pub mod subscription_defense_bench;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("cybergym"),
        entrypoint: String::from("fdai-cybergym"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("cybergym") }


