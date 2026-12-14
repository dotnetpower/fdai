//! Independent Event-Driven Pantheon Roster Workers (`core-control-plane`, Constitution Principle 5).
//!
//! Expands active runtime event-bus subscribers beyond the core trio (`Huginn`, `Forseti`, `Saga`)
//! to cover the broader Pantheon operational roles (`Heimdall`, `Odin`, `Tyr`, `Mimir`, `Bragi`,
//! `Vidar`, `Freya`, `Thor-router`) over `PantheonEventBus` pub/sub only (zero direct calls,
//! zero shared mutable workflow state, `execution_authority = false`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;
use std::sync::atomic::AtomicU64;

#[derive(Clone, Debug)]
pub struct RosterAgentTelemetry {
    pub agent: &'static str,
    pub subscribed_topic: &'static str,
    pub role_summary: &'static str,
    pub events_observed: Arc<AtomicU64>,
}

#[derive(Clone)]
pub struct PantheonRosterRuntime {
    workers: Arc<Vec<RosterAgentTelemetry>>,
}

impl Default for PantheonRosterRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl PantheonRosterRuntime {
    #[must_use]
    pub fn new() -> Self {
        let specs: &[(&'static str, &'static str, &'static str)] = &[
            ("Heimdall", TOPIC_OBJECT_CHANGE, "observer_drift_and_effect_verification"),
            ("Odin", TOPIC_OBJECT_CHANGE, "temporal_causal_rca_and_preventive_abduction"),
            ("Tyr", TOPIC_OBJECT_VERDICT, "security_posture_and_blast_radius_triage"),
            ("Mimir", TOPIC_OBJECT_AUDIT, "policy_catalog_and_operational_learning"),
            ("Bragi", TOPIC_OBJECT_VERDICT, "operator_briefing_and_evidence_narration"),
            ("Vidar", TOPIC_OBJECT_CHANGE, "readonly_provider_probe_verification"),
            ("Freya", TOPIC_OBJECT_VERDICT, "slo_error_budget_and_cost_guard"),
            ("Thor-Boundary", TOPIC_OBJECT_VERDICT, "hil_gated_isolated_executor_routing"),
        ];
        let workers = specs
            .iter()
            .map(|&(agent, subscribed_topic, role_summary)| RosterAgentTelemetry {
                agent,
                subscribed_topic,
                role_summary,
                events_observed: Arc::new(AtomicU64::new(0)),
            })
            .collect();
        Self {
            workers: Arc::new(workers),
        }
    }

    pub fn spawn_event_subscribers(&self, bus: &PantheonEventBus) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        for w in self.workers.iter() {
            let counter = Arc::clone(&w.events_observed);
            let topic = w.subscribed_topic;
            let mut rx = match topic {
                TOPIC_OBJECT_CHANGE => bus.subscribe_changes(),
                TOPIC_OBJECT_VERDICT => bus.subscribe_verdicts(),
                _ => bus.audit_tx.subscribe(),
            };
            tokio::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(_env) => {
                            counter.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
        }
    }

    #[must_use]
    pub fn snapshot_json(&self) -> Value {
        let active_workers: Vec<Value> = self
            .workers
            .iter()
            .map(|w| {
                json!({
                    "agent": w.agent,
                    "subscribed_topic": w.subscribed_topic,
                    "role_summary": w.role_summary,
                    "events_observed": w.events_observed.load(Ordering::Relaxed),
                    "execution_authority": false,
                })
            })
            .collect();
        json!({
            "core_trio": ["Huginn", "Forseti", "Saga"],
            "expanded_event_workers": active_workers,
            "total_active_event_agents": 3 + active_workers.len(),
            "bus_mode": "pg_outbox_plus_redpanda_pubsub",
        })
    }
}

pub fn build_pantheon_roster_routes(roster: PantheonRosterRuntime) -> Router {
    Router::new()
        .route(
            "/internal/pantheon/roster",
            get(move || {
                let r = roster.clone();
                async move { (StatusCode::OK, fdai_http_runtime::axum::Json(r.snapshot_json())) }
            }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pantheon_roster_runtime_registers_expanded_non_executing_event_agents() {
        let roster = PantheonRosterRuntime::new();
        let snap = roster.snapshot_json();
        assert_eq!(snap["total_active_event_agents"], 11);
        let workers = snap["expanded_event_workers"].as_array().expect("workers");
        assert_eq!(workers.len(), 8);
        assert!(workers.iter().all(|w| w["execution_authority"] == false));
    }
}
