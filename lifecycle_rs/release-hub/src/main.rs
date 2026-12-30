// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::hub_jobs::{run_hub_bootstrap, run_hub_migration, HubMigration};

async fn bootstrap() -> Result<(), String> {
    run_hub_bootstrap()
        .await
        .map_err(|reason| format!("Hub bootstrap rejected: {reason}"))
}

async fn migrate() -> Result<(), String> {
    let found = run_hub_migration("release-hub")
        .await
        .map_err(|e| format!("Release Hub schema migration was not confirmed: {e}"))?;
    if found == HubMigration::File {
        println!("Release Hub uses a state file; there is no schema to migrate.");
        return Ok(());
    }
    fdai_release_hub::migrate_customer_installations().await?;
    println!("Release Hub schema is ready.");
    Ok(())
}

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
    // The manual Container Apps Jobs pass one of these as their only argument.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let job = match args.as_slice() {
        [verb] if verb == "bootstrap" => Some(bootstrap().await),
        [verb] if verb == "migrate" => Some(migrate().await),
        _ => None,
    };
    if let Some(result) = job {
        if let Err(message) = result {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }
    fdai_http_runtime::run_standard_service_main(
        fdai_release_hub::build_service_descriptor(),
        fdai_release_hub::probe_healthz(),
        fdai_release_hub::build_service_axum_routes(),
        "release-hub",
        8022,
        true,
    )
    .await;
}
