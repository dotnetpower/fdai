#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_manager::build_service_descriptor(),
        fdai_manager::probe_healthz(),
        fdai_manager::build_service_http_router(),
        fdai_manager::build_service_axum_routes(),
        "manager",
        8023,
        false,
    )
    .await;
}
