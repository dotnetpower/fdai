// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    let licensing_args: Vec<String> = std::env::args().skip(1).collect();
    if licensing_args.first().is_some_and(|arg| matches!(arg.as_str(),
        "--publish-licensing-notice-once" | "--activate-installation-trial" | "--commission-approved-installation-trial"
    )) {
        use fdai_core_control_plane::licensing_notice_runtime as licensing;
        let result = match licensing_args.as_slice() {
            [flag] if flag == "--publish-licensing-notice-once" => licensing::publish_once_from_env().await,
            [flag, anchor] if flag == "--activate-installation-trial" => licensing::activate_trial_from_env(anchor).await,
            [flag] if flag == "--commission-approved-installation-trial" => licensing::commission_approved_trial_from_env().await,
            _ => Err("Invalid native installation licensing command."),
        };
        match result {
            Ok(()) => println!("Installation licensing operation verified."),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(job) = fdai_core_control_plane::scheduled_jobs::command(&licensing_args) {
        match fdai_core_control_plane::scheduled_jobs::run(job).await {
            Ok(found) => println!("{job}: {found}"),
            Err(problem) => {
                eprintln!("{job}: {problem}");
                std::process::exit(1);
            }
        }
        return;
    }
    let desc = fdai_core_control_plane::build_service_descriptor();
    if desc.validate().is_err() { std::process::exit(1); }
    let health = fdai_core_control_plane::probe_healthz();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--check" || a == "--self-test") {
        let auth_mode = fdai_http_runtime::OperatorAuthenticator::from_env()
            .map(|a| a.mode_label())
            .unwrap_or("config-error");
        println!("SERVICE_READY service={} runtime=axum-0.8 auth={} health_bytes={}", desc.service_id, auth_mode, health.len());
        return;
    }
    if args.iter().any(|a| a == "--validate-ontology-catalog") {
        match fdai_core_control_plane::ontology_catalog_sync::validate_catalog_on_disk() {
            Ok((summary, release)) => {
                println!(
                    "ONTOLOGY_CATALOG_VALID object_types={} link_types={} interfaces={} functions={} actions={} isolated={} release={}",
                    summary.object_type_count,
                    summary.link_type_count,
                    summary.interface_type_count,
                    summary.function_type_count,
                    summary.action_type_count,
                    summary.isolated_object_types.len(),
                    release.digest
                );
                return;
            }
            Err(err) => {
                eprintln!("ontology catalog validation failed: {err}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--sync-ontology-catalog") {
        match fdai_core_control_plane::ontology_catalog_sync::sync_catalog_to_postgres_from_env().await {
            Ok(receipt) => {
                println!(
                    "ONTOLOGY_CATALOG_SYNCED object_types={} link_types={} release={}",
                    receipt.object_types_synced, receipt.link_types_synced, receipt.release_digest
                );
                return;
            }
            Err(err) => {
                eprintln!("ontology catalog sync failed: {err}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--materialize-catalogs") {
        match fdai_core_control_plane::catalog_materializer::materialize_from_env().await {
            Ok(receipt) => {
                if let Ok(json_str) = fdai_http_runtime::serde_json::to_string_pretty(&receipt) {
                    println!("{json_str}");
                }
                if !receipt.failures.is_empty() {
                    std::process::exit(1);
                }
                return;
            }
            Err(err) => {
                eprintln!("authoritative catalog materialization failed: {err}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--compact-ontology-storage") {
        match fdai_core_control_plane::telemetry_series_collector::compact_ontology_storage_from_env().await {
            Ok(receipt) => {
                println!(
                    "ONTOLOGY_STORAGE_COMPACTED hot_to_warm={} hot_cap={} warm_to_cold={} bitemp_to_cold={} cold_expired={}",
                    receipt.hot_to_warm_batches_run,
                    receipt.hot_cap_trim_run,
                    receipt.warm_to_cold_run,
                    receipt.bitemporal_to_cold_run,
                    receipt.cold_expired_run
                );
                return;
            }
            Err(err) => {
                eprintln!("ontology storage compaction failed: {err}");
                std::process::exit(1);
            }
        }
    }
    // Workers read their configuration when they start, so load the saved settings first.
    fdai_http_runtime::runtime_settings_store::load_and_watch_from_env().await;
    fdai_http_runtime::access_limits::load_and_watch_from_env().await;
    if args.iter().any(|a| a == "--sync-inventory-once") {
        use fdai_core_control_plane::azure_inventory_observer::{AzureInventoryObserverState, CycleOutcome};
        let observer = AzureInventoryObserverState::from_env();
        let wait = std::time::Duration::from_secs(120);
        let poll = std::time::Duration::from_secs(5);
        match observer.run_sync_once_waiting(wait, poll).await {
            Ok(CycleOutcome::Completed(snap)) => {
                if let Ok(json_str) = fdai_http_runtime::serde_json::to_string_pretty(&snap) {
                    println!("{json_str}");
                }
                return;
            }
            Ok(CycleOutcome::Skipped(_)) => {
                println!("inventory sync skipped: another process is scanning; this run collected nothing");
                return;
            }
            Err(err) => {
                eprintln!("inventory sync failed: {err}");
                std::process::exit(1);
            }
        }
    }
    let cfg = fdai_http_runtime::ServerRuntimeConfig::from_env_and_args(
        "core-control-plane",
        8014,
        false,
        &args,
    );
    fdai_core_control_plane::telemetry_series_collector::spawn_temporal_causal_schema_bootstrap();
    fdai_core_control_plane::catalog_sync::spawn_startup_catalog_bootstrap();
    fdai_core_control_plane::observed_subscriptions::spawn_refresh_from_env();
    fdai_core_control_plane::startup_readiness::spawn_startup_readiness_publisher();
    fdai_core_control_plane::licensing_notice_runtime::spawn_from_env();
    let observer_state =
        fdai_core_control_plane::azure_inventory_observer::AzureInventoryObserverState::from_env();
    observer_state.spawn_background_loop();
    let log_observer_state =
        fdai_core_control_plane::azure_log_observer::AzureLogObserverState::from_env();
    log_observer_state.spawn_background_loop();
    let pantheon_state =
        fdai_core_control_plane::pantheon_control_loop::PantheonControlLoopState::from_env()
            .with_discovery_progress(observer_state.discovery_progress());
    pantheon_state.spawn_pantheon_agents();
    pantheon_state.spawn_rule_recheck(observer_state.clone());
    let deliberation_state =
        fdai_core_control_plane::pantheon_deliberation::PantheonDeliberationState::from_env();
    deliberation_state.spawn_background_loop();
    if let Some(sink) = pantheon_state.signal_sink() {
        fdai_core_control_plane::agent_runtime::relay_collectors(
            sink,
            observer_state.subscribe(),
            log_observer_state.subscribe_anomalies(),
        );
    }
    fdai_core_control_plane::telemetry_series_collector::spawn_background_compaction_loop();
    fdai_core_control_plane::llm_budget_lease::shared_llm_guardrail_state()
        .spawn_background_watchdog_and_sync();
    let service_routes = fdai_core_control_plane::build_service_axum_routes_with_deliberation(
        observer_state,
        log_observer_state,
        pantheon_state,
        deliberation_state,
    );
    if let Err(err) = fdai_http_runtime::serve_axum_http_with_routes(cfg, service_routes).await {
        eprintln!("axum server error ({}): {err}", desc.service_id);
        std::process::exit(1);
    }
}
