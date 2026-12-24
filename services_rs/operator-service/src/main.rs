#[tokio::main]
async fn main() {
    fdai_http_runtime::run_guarded_service_main(
        fdai_operator_service::build_service_descriptor(),
        fdai_operator_service::probe_healthz(),
        fdai_operator_service::build_service_http_router(),
        fdai_operator_service::build_service_axum_routes(),
        "operator-service",
        8010,
        true,
        Some(fdai_operator_service::build_dispatcher_route_guard(
            fdai_operator_service::stencil_guard::OperatorStencilGuard::from_current_env(),
        )),
    )
    .await;
}
