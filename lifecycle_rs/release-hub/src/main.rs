#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_release_hub::build_service_descriptor(),
        fdai_release_hub::probe_healthz(),
        fdai_release_hub::build_service_http_router(),
        fdai_release_hub::build_service_axum_routes(),
        "release-hub",
        8022,
        true,
    )
    .await;
}
