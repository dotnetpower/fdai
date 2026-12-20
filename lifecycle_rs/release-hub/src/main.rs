#[tokio::main]
async fn main() {
    if std::env::args_os()
        .skip(1)
        .eq(["--migrate-customer-installations"])
    {
        match fdai_release_hub::migrate_customer_installations().await {
            Ok(()) => println!("Customer installation schema is ready."),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return;
    }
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
