// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/// Keeps every line that this service prints to stderr in its operation log.
macro_rules! eprintln {
    ($($arg:tt)*) => { fdai_http_runtime::log_line!($($arg)*) };
}

#[cfg(test)]
mod test_database;
#[cfg(test)]
mod test_sign_in;
#[cfg(test)]
mod temporal_causal_pg_tests;
#[cfg(test)]
mod ontology_writes_pg_tests;
#[cfg(test)]
mod operator_requests_pg_tests;
mod activity_log_pace;
pub mod agent_runtime;
pub mod aks_observer_snapshot;
pub mod aks_outbound_connector;
pub mod aks_persistence;
pub mod alert_hil_thor_bridge;
pub mod ai_mcp_and_rule_evolution;
pub mod autonomous_proof_governance;
pub mod azure_hot_causal_agent_orchestrator;
pub mod azure_inventory_observer;
pub mod azure_log_observer;
pub mod azure_log_observer_telemetry;
pub mod gpu_driver_telemetry_sync;
pub(crate) mod cost_collection;
pub(crate) mod denied_reads;
pub(crate) mod cost_spike;
pub mod observation_campaign_collectors;
mod observation_campaign_capacity;
mod observation_campaign_expiry;
mod observation_campaign_network;
mod observation_campaign_own_backup;
mod observation_campaign_recovery;
mod observation_campaign_availability;
mod observation_campaign_resource_health;
mod standing_alerts;
pub mod observation_campaign_service_health;
pub mod service_health_report_signals;
pub mod observed_subscriptions;
pub mod catalog_materializer;
mod catalog_declarations;
pub mod catalog_sync;
mod catalog_types;
pub mod catalog_yaml;
mod change_nodes;
pub mod effect_observation_gateway;
pub mod llm_budget_lease;
pub mod mandatory_monitoring_observer;
pub mod ontology_catalog_sync;
pub mod operational_alert_dispatcher;
pub mod pantheon_control_loop;
pub mod realtime_event_ingress;
pub mod pantheon_deliberation;
pub mod pg_direct_access_guard;
pub mod realtime_admin_alert_bridge;
mod monitoring_settings;
mod setting_changes;
mod normal_work;
mod rule_switches;
pub mod scheduled_jobs;
pub mod startup_readiness;
pub mod subscription_shield_collector;
pub mod subscription_shield_gateway;
pub mod telemetry_concept_map;
pub mod telemetry_gateway;
mod keep_running;
pub mod telemetry_series_collector;
pub mod threat_coverage_gateway;
pub(crate) mod temporal_causal_hypothesis_links;
pub(crate) mod temporal_causal_pairs;
pub mod temporal_causal_worker;
pub mod threat_intel_feed;
pub mod conversation_tools;
pub mod telemetry_wave23_extensions;
pub mod vidar_agent;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("core-control-plane"),
        entrypoint: String::from("fdai-core-control-plane"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_observer(
        azure_inventory_observer::AzureInventoryObserverState::from_env(),
    )
}

pub fn build_service_axum_routes_with_observer(
    observer_state: azure_inventory_observer::AzureInventoryObserverState,
) -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_observers(
        observer_state,
        azure_log_observer::AzureLogObserverState::from_env(),
    )
}

pub fn build_service_axum_routes_with_observers(
    observer_state: azure_inventory_observer::AzureInventoryObserverState,
    log_observer_state: azure_log_observer::AzureLogObserverState,
) -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_pantheon(
        observer_state,
        log_observer_state,
        pantheon_control_loop::PantheonControlLoopState::from_env(),
    )
}

pub fn build_service_axum_routes_with_pantheon(
    observer_state: azure_inventory_observer::AzureInventoryObserverState,
    log_observer_state: azure_log_observer::AzureLogObserverState,
    pantheon_state: pantheon_control_loop::PantheonControlLoopState,
) -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_deliberation(
        observer_state,
        log_observer_state,
        pantheon_state,
        pantheon_deliberation::PantheonDeliberationState::from_env(),
    )
}

pub fn build_service_axum_routes_with_deliberation(
    observer_state: azure_inventory_observer::AzureInventoryObserverState,
    log_observer_state: azure_log_observer::AzureLogObserverState,
    pantheon_state: pantheon_control_loop::PantheonControlLoopState,
    deliberation_state: pantheon_deliberation::PantheonDeliberationState,
) -> fdai_http_runtime::axum::Router {
    let connector_state = aks_outbound_connector::ConnectorGatewayState::from_env();
    let shield_state = subscription_shield_gateway::SubscriptionShieldGatewayState::from_env()
        .watching(&observer_state);
    let threat_shield_state = shield_state.clone();
    let threat_signals = pantheon_state.signal_sink();
    let pg_guard_state = pg_direct_access_guard::PgDirectAccessGuardState::from_env();
    let telemetry_gateway_state = telemetry_gateway::TelemetryGatewayState::from_env();
    fdai_http_runtime::axum::Router::new()
        .merge(aks_outbound_connector::build_connector_gateway_routes(
            connector_state,
        ))
        .merge({
            subscription_shield_gateway::threat_feed_schedule::spawn_threat_feed_schedule(
                shield_state.clone(),
            );
            subscription_shield_gateway::spawn_arg_uami_pool_scheduler_if_enabled(
                shield_state.clone(),
            );
            subscription_shield_gateway::spawn_live_shield_observer_if_enabled(
                shield_state.clone(),
            );
            subscription_shield_gateway::spawn_initial_operator_projection_sync(
                shield_state.clone(),
            );
            subscription_shield_gateway::spawn_sensor_silence_watchdog_if_enabled(
                shield_state.clone(),
            );
            if let Ok(dsn) = std::env::var("FDAI_DATABASE_URL") {
                subscription_shield_gateway::spawn_saved_exemptions_sync(shield_state.clone(), dsn);
            }
            subscription_shield_gateway::build_subscription_shield_routes(shield_state)
        })
        .merge(azure_inventory_observer::build_inventory_observer_routes(
            observer_state,
        ))
        .merge(azure_log_observer::build_log_observer_routes(
            log_observer_state,
        ))
        .merge({
            let ext_state = observation_campaign_collectors::ObservationCampaignCollectorsState::from_env();
            ext_state.spawn_background_loop();
            observation_campaign_collectors::build_extended_collectors_routes(ext_state)
        })
        .merge({
            pg_guard_state.spawn_background_status_sync();
            pg_direct_access_guard::build_pg_direct_access_routes(pg_guard_state)
        })
        .merge({
            let causal_worker = temporal_causal_worker::TemporalCausalWorkerState::from_env();
            causal_worker.spawn_background_loop();
            temporal_causal_worker::build_temporal_causal_worker_routes(causal_worker)
        })
        .merge(operational_alert_dispatcher::build_operational_alert_routes())
        .merge(realtime_event_ingress::build_realtime_ingress_routes(
            realtime_event_ingress::RealtimeIngressState::from_env_with_shield(
                pantheon_state.signal_sink(),
                Some(threat_shield_state.clone()),
            ),
        ))
        .merge({
            let agents = pantheon_state.agent_runtime();
            pantheon_control_loop::build_pantheon_control_loop_routes(pantheon_state)
                .merge(agent_runtime::build_agent_runtime_routes(agents))
        })
        .merge(pantheon_deliberation::build_deliberation_routes(
            deliberation_state,
        ))
        .merge(llm_budget_lease::build_llm_guardrail_routes(
            llm_budget_lease::shared_llm_guardrail_state(),
        ))
        .merge({
            let mandatory_state =
                mandatory_monitoring_observer::MandatoryMonitoringObserverState::from_env();
            mandatory_state.spawn_background_lanes_if_enabled();
            mandatory_monitoring_observer::build_mandatory_monitoring_routes(mandatory_state)
        })
        .merge(ontology_catalog_sync::build_ontology_catalog_routes())
        .merge(effect_observation_gateway::build_effect_observation_routes())
        .merge(alert_hil_thor_bridge::build_alert_hil_thor_routes())
        .merge(startup_readiness::build_startup_readiness_routes())
        .merge(telemetry_gateway::build_telemetry_gateway_routes(
            telemetry_gateway_state.clone(),
        ))
        .merge(telemetry_wave23_extensions::build_telemetry_wave23_routes(
            telemetry_gateway_state,
        ))
        .merge(telemetry_series_collector::build_telemetry_and_storage_routes())
        .merge(threat_coverage_gateway::build_threat_coverage_routes_with_state(
            threat_coverage_gateway::ThreatCoverageGatewayState::new(
                threat_shield_state,
                threat_signals,
            ),
        ))
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("core-control-plane") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }
}
pub mod licensing_notice_runtime;
