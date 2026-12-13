#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_operator_service::build_service_descriptor(),
        fdai_operator_service::probe_healthz(),
        fdai_operator_service::build_service_http_router(),
        fdai_operator_service::build_service_axum_routes(),
        "operator-service",
        8010,
        true,
    )
    .await;
}
