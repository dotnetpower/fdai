#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_agent::build_service_descriptor(),
        fdai_agent::probe_healthz(),
        fdai_agent::build_service_http_router(),
        fdai_agent::build_service_axum_routes(),
        "agent",
        8024,
        false,
    )
    .await;
}
