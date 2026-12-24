pub mod migrated;
pub mod slack_bidirectional_gateway;
pub mod slack_channel_formatter;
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

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    migrated::build_migrated_router()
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
    build_service_axum_routes_with_stencil(stencil_guard::OperatorStencilGuard::from_current_env())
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
    let shield_projection = base_projection.with_slack_notifier(slack_state.clone());
    let stencil_guard = std::sync::Arc::new(stencil);
    fdai_http_runtime::build_migrated_routes_router(build_service_http_router)
        .merge(licensing_notice::routes(std::sync::Arc::clone(&stencil_guard)))
        .merge(
            subscription_shield_projection::build_subscription_shield_projection_routes(
                shield_projection,
            ),
        )
        .merge(
            slack_bidirectional_gateway::build_slack_bidirectional_routes(slack_state),
        )
        .layer(fdai_http_runtime::axum::middleware::from_fn_with_state(
            stencil_guard,
            stencil_guard::stencil_guard_middleware,
        ))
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

    #[test]
    fn cleaned_migrated_projections_return_native_rust_values() {
        let mut rec = std::collections::BTreeMap::new();
        rec.insert(String::from("case_kind"), String::from("report_line"));
        assert_eq!(
            migrated::assignment_notice::assignment_notice_from_record(rec),
            Ok(String::from("1.3.0"))
        );

        let mut rev = std::collections::BTreeMap::new();
        rev.insert(String::from("decision"), String::from("approve"));
        let res = migrated::postgres_iam_access_projection::reviewed_access_request(
            std::collections::BTreeMap::new(),
            rev,
        )
        .expect("reviewed");
        assert_eq!(res.get("status").map(String::as_str), Some("approved"));

        let mut r = std::collections::BTreeMap::new();
        r.insert(String::from("recovery_closed"), String::from("true"));
        let assessed = migrated::analyzer_lifecycle_projection::assessment(vec![r]).expect("assessed");
        assert_eq!(assessed.get("recovery_state").map(String::as_str), Some("verified"));
    }
}
mod licensing_notice;
