// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/// Keeps every line that this service prints to stderr in its operation log.
macro_rules! eprintln {
    ($($arg:tt)*) => { fdai_http_runtime::log_line!($($arg)*) };
}

mod approval_queue_state;
mod chat_access;
mod chat_alerts;
pub mod slack_bidirectional_gateway;
pub mod slack_channel_formatter;
pub mod telegram_gateway;
pub mod stencil_guard;
pub use fdai_contracts::sse_guard;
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

/// Applies the edition boundary to the shared console dispatcher, which serves every route that is
/// not registered in [`build_service_axum_routes_with_stencil`].
#[must_use]
pub fn build_dispatcher_route_guard(
    stencil: stencil_guard::OperatorStencilGuard,
) -> fdai_http_runtime::RouteGuard {
    std::sync::Arc::new(move |method, path| stencil.refusal(method, path))
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    let stencil = stencil_guard::OperatorStencilGuard::from_current_env();
    approval_queue_state::publish(stencil.check_path("/hil-queue").is_ok());
    build_service_axum_routes_with_stencil(stencil)
}

pub fn build_service_axum_routes_with_stencil(
    stencil: stencil_guard::OperatorStencilGuard,
) -> fdai_http_runtime::axum::Router {
    let base_projection =
        subscription_shield_projection::SubscriptionShieldProjectionState::from_env();
    let slack_state = slack_bidirectional_gateway::SlackBidirectionalState::from_env()
        .with_projection_sink(base_projection.clone())
        .with_approvals_enabled(stencil.check_path("/hil-queue").is_ok());
    slack_bidirectional_gateway::spawn_slack_socket_mode_worker(slack_state.clone());
    let telegram = telegram_gateway::TelegramGateway::default();
    telegram_gateway::spawn(telegram.clone());
    let shield_projection = base_projection.with_slack_notifier(slack_state.clone());
    let stencil_guard = std::sync::Arc::new(stencil);
    fdai_http_runtime::axum::Router::new()
        .merge(licensing_notice::routes(std::sync::Arc::clone(&stencil_guard)))
        .merge(
            subscription_shield_projection::build_subscription_shield_projection_routes(
                shield_projection,
            ),
        )
        .merge(
            slack_bidirectional_gateway::build_slack_bidirectional_routes(slack_state),
        )
        .merge(telegram_gateway::routes(telegram))
        .layer(fdai_http_runtime::axum::middleware::from_fn_with_state(
            stencil_guard,
            stencil_guard::stencil_guard_middleware,
        ))
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("operator-service") }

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
mod licensing_notice;
