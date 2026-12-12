pub mod migrated;
pub mod slack_bidirectional_gateway;
pub mod slack_channel_formatter;
pub mod sse_guard;
pub mod strangler_oracle;
pub mod subscription_shield_projection;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("operator-service"),
        entrypoint: String::from("fdai-operator-service"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    migrated::build_migrated_router()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    let shield_projection =
        subscription_shield_projection::SubscriptionShieldProjectionState::from_env();
    let slack_state = slack_bidirectional_gateway::SlackBidirectionalState::from_env();
    slack_bidirectional_gateway::spawn_slack_socket_mode_worker(slack_state.clone());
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
            subscription_shield_projection::build_subscription_shield_projection_routes(
                shield_projection,
            ),
        )
        .merge(
            slack_bidirectional_gateway::build_slack_bidirectional_routes(slack_state),
        )
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("operator-service") }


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
