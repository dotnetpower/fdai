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
    let desc = fdai_core_control_plane::build_service_descriptor();
    if desc.validate().is_err() { std::process::exit(1); }
    let health = fdai_core_control_plane::probe_healthz();
    let router = fdai_core_control_plane::build_service_http_router();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--check" || a == "--self-test") {
        let auth_mode = fdai_http_runtime::OperatorAuthenticator::from_env()
            .map(|a| a.mode_label())
            .unwrap_or("config-error");
        println!("SERVICE_READY service={} runtime=axum-0.8 auth={} health_bytes={} routes={}", desc.service_id, auth_mode, health.len(), router.total_method_bindings());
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
        fdai_core_control_plane::pantheon_control_loop::PantheonControlLoopState::from_env();
    pantheon_state.spawn_pantheon_agents();
    let deliberation_state =
        fdai_core_control_plane::pantheon_deliberation::PantheonDeliberationState::from_env();
    deliberation_state.spawn_background_loop();
    // Mechanical relay: bridge Azure Inventory Observer delta notifications into Huginn ingress
    // with deterministic backpressure escalation (never silently drops delta bursts).
    {
        let mut obs_rx = observer_state.subscribe();
        let relay_tx = pantheon_state.relay_sender();
        tokio::spawn(async move {
            loop {
                match obs_rx.recv().await {
                    Ok(ev) if ev.delta_total > 0 => {
                        if ev.changed_resource_ids.is_empty()
                            || ev.delta_total > ev.changed_resource_ids.len()
                            || ev.changed_resource_ids.len() > 256
                        {
                            let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                                resource_id: String::from("*"),
                                resource_type: format!("inventory.{}", ev.lane),
                                change_kind: String::from("delta_overflow_full_reconcile"),
                                source: String::from("fdai.delivery.azure_inventory_observer"),
                            };
                            if relay_tx.send(notif).await.is_err() {
                                break;
                            }
                        } else {
                            let mut backpressure_hit = false;
                            for rid in &ev.changed_resource_ids {
                                let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                                    resource_id: rid.clone(),
                                    resource_type: format!("inventory.{}", ev.lane),
                                    change_kind: String::from("delta"),
                                    source: String::from("fdai.delivery.azure_inventory_observer"),
                                };
                                match relay_tx.try_send(notif) {
                                    Ok(()) => {}
                                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                                        backpressure_hit = true;
                                        break;
                                    }
                                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return,
                                }
                            }
                            if backpressure_hit {
                                eprintln!(
                                    "[inventory-relay] Huginn channel saturated during delta_total={}; escalating to blocking full reconcile",
                                    ev.delta_total
                                );
                                let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                                    resource_id: String::from("*"),
                                    resource_type: format!("inventory.{}", ev.lane),
                                    change_kind: String::from("backpressure_full_reconcile"),
                                    source: String::from("fdai.delivery.azure_inventory_observer"),
                                };
                                if relay_tx.send(notif).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        eprintln!("[inventory-relay] broadcast lagged by {skipped} events; requesting blocking resync");
                        let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                            resource_id: String::from("*"),
                            resource_type: String::from("inventory.resync"),
                            change_kind: String::from("lag_resync"),
                            source: String::from("fdai.delivery.azure_inventory_observer"),
                        };
                        if relay_tx.send(notif).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
    // Mechanical relay: bridge Azure Log Observer error-burst resources into Huginn ingress
    // with deterministic backpressure escalation.
    {
        let mut log_rx = log_observer_state.subscribe_anomalies();
        let relay_tx = pantheon_state.relay_sender();
        tokio::spawn(async move {
            loop {
                match log_rx.recv().await {
                    Ok(rids) => {
                        let mut backpressure_hit = false;
                        for rid in rids.into_iter().take(64) {
                            let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                                resource_id: rid,
                                resource_type: String::from("observability.log-error-burst"),
                                change_kind: String::from("anomaly"),
                                source: String::from("fdai.delivery.azure_log_observer"),
                            };
                            match relay_tx.try_send(notif) {
                                Ok(()) => {}
                                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                                    backpressure_hit = true;
                                    break;
                                }
                                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return,
                            }
                        }
                        if backpressure_hit {
                            eprintln!("[log-relay] Huginn channel saturated; escalating to blocking full reconcile");
                            let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                                resource_id: String::from("*"),
                                resource_type: String::from("observability.log-error-burst"),
                                change_kind: String::from("backpressure_full_reconcile"),
                                source: String::from("fdai.delivery.azure_log_observer"),
                            };
                            if relay_tx.send(notif).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        eprintln!("[log-relay] broadcast lagged by {skipped} events; escalating to blocking resync");
                        let notif = fdai_core_control_plane::pantheon_control_loop::RelayChangeNotification {
                            resource_id: String::from("*"),
                            resource_type: String::from("observability.log-error-burst"),
                            change_kind: String::from("lag_resync"),
                            source: String::from("fdai.delivery.azure_log_observer"),
                        };
                        if relay_tx.send(notif).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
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
    if let Err(err) = fdai_http_runtime::serve_axum_http_with_routes(cfg, router, service_routes).await {
        eprintln!("axum server error ({}): {err}", desc.service_id);
        std::process::exit(1);
    }
}
