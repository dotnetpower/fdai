// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Subscription-Wide Security Shield Gateway (`core-control-plane`).
//!
//! Bridges live Azure Resource Graph + RBAC + NSG + Activity Log telemetry (`Huginn`/`Heimdall`)
//! into `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`,
//! dispatches shadow-mode HIL-gated notifications via the `notifications-matrix.yaml` contract
//! with `on_all_fail = hil_escalate`, and enforces fail-closed constant-time operator auth.
#![forbid(unsafe_code)]
#![deny(clippy::all)]


use crate::ai_mcp_and_rule_evolution::{
    register_candidate_for_governance_workbench, synthesize_unknown_vuln_rule_candidate,
    synthesize_unknown_vuln_rule_candidate_with_hot, GovernanceCandidateRecord,
};
use fdai_contracts::azure_resource_hot_causal::{
    AzureReadOnlyProbeOutcomeContract, AzureResourceHotCausalReportContract,
};
use fdai_contracts::subscription_security::{
    AttackPathSeverity, SecurityActivitySignal, SecurityAlertNotification, SecurityEdge,
    SecurityExemption, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionDefenseAssessment, SubscriptionSecuritySnapshot,
};
use fdai_domain_core::azure_resource_hot_causal_shield::{
    diff_azure_hot_causal_reports, evaluate_azure_resource_hot_causal_shield,
    settle_azure_hot_causal_ticket, AzureResourceHotCausalInput, AzureSecurityCausalPairInput,
    AZURE_HOT_CAUSAL_DOMAIN_SLUG,
};
use fdai_domain_core::higher_order_monitor::{
    HotDomainCalibrationState, NegativeConformanceLedger,
};
use fdai_domain_core::temporal_causal::{MetricTimeSeries, TelemetryPoint};
use fdai_domain_core::subscription_security_shield::{
    beyond_accounts, evaluate_security_invariants, evaluate_subscription_defense, simulate_counterfactual_compromise,
    SecurityInvariantDsl, ROUTE_ATTACK_PATH_ALERT, ROUTE_POSTURE_DIGEST_DAILY,
    SHADOW_AUTONOMY_MODE, TRUST_TIER_A2_OPERATIONAL_ALERT, TRUST_TIER_A4_DIGEST,
};
#[cfg(test)]
use fdai_http_runtime::axum::http::header;
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, RwLock};

mod models_and_ledger;
mod shield_http_handlers;
#[allow(unused_imports)]
pub use models_and_ledger::{HEADER_OPERATOR_TOKEN, MAX_SHIELD_BODY_BYTES, MAX_TRACKED_SUBSCRIPTIONS, MAX_DISPATCH_RECEIPTS, MAX_COOLDOWNS_PER_SUBSCRIPTION, MAX_BUNDLE_RESOURCES, MAX_EXEMPTIONS_PER_SUBSCRIPTION, MAX_CANDIDATE_RULES, MAX_PROBE_OUTCOMES_PER_SUBSCRIPTION, MAX_PROBE_DETAIL_BYTES, MAX_GUARD_KEY_BYTES, MAX_EXEMPTION_TTL_MS, NotificationDispatchReceipt, AzureResourceGraphRecord, AzureRoleBindingRecord, AzureNsgExposureRecord, AzureSubscriptionTelemetryBundle, ShieldEvaluationResponse, WireTelemetryPoint, WireMetricTimeSeries, WireCausalPairInput, AzureHotCausalPredictRequest, AzureHotCausalVerifyProbesRequest, AzureHotCausalSettleRequest, GovernanceExemptionSyncRequest, CandidateRuleRegisterRequest, CandidateRulePromoteRequest, SubscriptionShieldGatewayState, project_azure_inventory_to_snapshot, dispatch_security_notifications};
#[allow(unused_imports)]
use models_and_ledger::{MIN_LIVE_PROBE_COOLDOWN_MS, EMBEDDED_ATTACK_PATH_CATALOG_JSON, EMBEDDED_GOVERNANCE_SECURITY_RULES_JSON, EmbeddedSecurityRulePolicy, embedded_security_rule_policies, find_embedded_security_rule_policy, is_safe_governance_token, StoredHotCausalContext, ShieldLedger, default_skew_ms, default_max_lag, default_observer_window, default_poll_interval, default_true, is_wildcard_target, is_valid_subscription_id, json_no_store, classify_node_kind, prop_bool, prop_str, prop_f64, route_channels, evaluate_and_record, };
#[allow(unused_imports)]
use shield_http_handlers::{handle_catalog, handle_evaluate, handle_project_azure, handle_get_assessment, handle_summary, handle_collect_live, AutonomousCycleHttpRequest, handle_hot_causal_autonomous_cycle, AdversarialEvalHttpRequest, handle_hot_causal_adversarial_eval, McpAuditRequest, TaintCheckRequest, handle_eventgrid_delta, handle_ingest_multi_surface, handle_mcp_audit};
mod agentic_breakout_ledger;
mod decoy_alerts;
mod dynamic_rules_routes;
pub use dynamic_rules_routes::spawn_initial_operator_projection_sync;
pub mod dynamic_rules_runtime;
mod handlers_core;
pub mod threat_feed_schedule;
pub mod threat_intel_cycle;
mod invariant_alert_bridge;
mod ontology_causal_hot_bridge;
mod outgoing_alerts;
mod saved_exemptions;
mod shield_memory;
pub use saved_exemptions::spawn_saved_exemptions_sync;
mod shield_persistence_and_discovery;
pub use shield_persistence_and_discovery::spawn_sensor_silence_watchdog_if_enabled;
pub mod uami_pool_persistence_and_scheduler;
mod uami_pool_routes;
pub use uami_pool_persistence_and_scheduler::{
    spawn_arg_uami_pool_scheduler_if_enabled, spawn_live_shield_observer_if_enabled,
};
#[allow(unused_imports)]
pub use handlers_core::{build_subscription_shield_routes};
#[allow(unused_imports)]
use handlers_core::{handle_taint_check, handle_list_exemptions, handle_revoke_exemption, handle_sync_exemptions, handle_list_rule_candidates, handle_register_rule_candidate, handle_promote_rule_candidate, now_unix_ms_clamped, validate_predict_request_inputs, handle_hot_causal_predict, handle_hot_causal_verify_probes, handle_hot_causal_settle, handle_hot_causal_summary, handle_hot_causal_subscription_detail};

impl SubscriptionShieldGatewayState {
    /// Lock-minimized read-only snapshot of live multi-subscription telemetry for the
    /// 15-trend Fleet Threat Coverage Matrix (holds the RwLock only to extract compact structs).
    #[must_use]
    pub fn snapshot_live_threat_telemetry(
        &self,
        now_unix_ms: i64,
    ) -> Vec<fdai_domain_core::threat_fleet_lifecycle::LiveShieldTelemetryInput> {
        use crate::subscription_shield_collector::SurfaceObservationStatus;
        use fdai_domain_core::threat_fleet_lifecycle::LiveShieldTelemetryInput;
        use std::collections::BTreeSet;

        let guard = self.ledger.read().unwrap_or_else(|e| e.into_inner());
        let mut sub_ids: BTreeSet<String> = BTreeSet::new();
        for k in guard.snapshots.keys() {
            sub_ids.insert(k.clone());
        }
        for k in guard.multi_surface_coverages.keys() {
            sub_ids.insert(k.clone());
        }
        for k in guard.sensor_heartbeats.keys() {
            sub_ids.insert(k.clone());
        }
        let active_dynamic_rules = guard.dynamic_rules.rules.len() as u64;
        let mut out = Vec::with_capacity(sub_ids.len());
        for sub_id in sub_ids {
            let snap = guard.snapshots.get(&sub_id);
            let ms = guard.multi_surface_coverages.get(&sub_id);
            let hbs = guard.sensor_heartbeats.get(&sub_id);
            let snapshot_age_secs = if let Some(s) = snap {
                if s.observed_at_ms > 0 && now_unix_ms >= s.observed_at_ms {
                    u64::try_from((now_unix_ms - s.observed_at_ms) / 1000).unwrap_or(0)
                } else {
                    s.freshness_seconds
                }
            } else {
                0
            };
            let (healthy_sensors, expected_sensors) = match hbs {
                Some(map) => {
                    let expected = map.values().filter(|h| h.expected_active).count() as u64;
                    let healthy = map
                        .values()
                        .filter(|h| {
                            h.expected_active
                                && now_unix_ms.saturating_sub(h.last_seen_ms) <= h.max_silence_ms
                        })
                        .count() as u64;
                    (healthy, expected)
                }
                None => (0, 0),
            };
            let observed = |st: SurfaceObservationStatus| st == SurfaceObservationStatus::Observed;
            out.push(LiveShieldTelemetryInput {
                subscription_id: sub_id,
                business_service_id: String::new(),
                snapshot_age_secs,
                resource_count: snap.map_or(0, |s| s.nodes.len() as u64),
                role_binding_count: snap.map_or(0, |s| s.edges.len() as u64),
                nsg_exposure_count: snap.map_or(0, |s| s.edges.len() as u64),
                activity_signal_count: snap.map_or(0, |s| s.activity_signals.len() as u64),
                entra_graph_observed: ms.is_some_and(|m| observed(m.entra_graph_status)),
                entra_la_observed: ms.is_some_and(|m| observed(m.entra_la_status)),
                defender_xdr_observed: ms.is_some_and(|m| observed(m.defender_xdr_status)),
                l7_waf_observed: ms.is_some_and(|m| observed(m.l7_waf_status)),
                ddos_observed: ms.is_some_and(|m| observed(m.ddos_status)),
                dataplane_pii_observed: ms.is_some_and(|m| observed(m.dataplane_pii_status)),
                healthy_sensor_count: healthy_sensors,
                expected_sensor_count: expected_sensors,
                active_dynamic_rule_count: active_dynamic_rules,
                cleanroom_dr_verified: false,
                ai_mlbom_verified: false,
                cicd_perimeter_observed: false,
                edge_gateway_observed: ms.is_some_and(|m| {
                    observed(m.l7_waf_status) || observed(m.ddos_status)
                }),
                telemetry_source: String::from("live_shield_ledger"),
            });
        }
        out
    }

    /// Test-only helper to seed a subscription's live snapshot + multi-surface receipt in-memory.
    #[cfg(test)]
    pub(crate) fn seed_live_telemetry_for_test(
        &self,
        snapshot: SubscriptionSecuritySnapshot,
        receipt: crate::subscription_shield_collector::MultiSurfaceCollectReceipt,
        healthy_sensors: usize,
        now_unix_ms: i64,
    ) {
        let mut guard = self.ledger.write().unwrap_or_else(|e| e.into_inner());
        let sub_id = snapshot.subscription_id.clone();
        guard.snapshots.insert(sub_id.clone(), snapshot);
        guard.multi_surface_coverages.insert(sub_id.clone(), receipt);
        let entry = guard.sensor_heartbeats.entry(sub_id).or_default();
        for i in 0..healthy_sensors {
            let sid = format!("sensor-{i}");
            entry.insert(
                sid.clone(),
                shield_persistence_and_discovery::TrackedSensorHeartbeat {
                    sensor_id: sid,
                    sensor_kind: String::from("defender_edr"),
                    last_seen_ms: now_unix_ms,
                    max_silence_ms: 300_000,
                    expected_active: true,
                },
            );
        }
    }
}

/// The alerts people would receive for the findings of a series of polls, first delivery only.
#[cfg(test)]
pub(crate) fn alerts_of_signals_for_test(
    polls: Vec<(i64, Vec<fdai_contracts::subscription_security::SecurityActivitySignal>)>,
) -> Vec<(fdai_contracts::subscription_security::AttackPathSeverity, String)> {
    let state = SubscriptionShieldGatewayState::new(None);
    let mut out = Vec::new();
    for (now, signals) in polls {
        let mut snapshot = SubscriptionSecuritySnapshot::new("00000000-0000-4000-8000-000000000001", now);
        snapshot.activity_signals = signals;
        // Without any resource nothing is judged.
        snapshot.nodes.push(fdai_contracts::subscription_security::SecurityNode::hardened_default(
            "vm-app-01",
            fdai_contracts::subscription_security::SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-app",
            "vm-app-01",
        ));
        let answer = evaluate_and_record(&state, snapshot, None).expect("evaluation");
        out.extend(
            answer.assessment.notifications.into_iter()
                // The invented polls are hours apart; the silence between them is not part of the test.
                .filter(|n| n.should_deliver_now && !n.title_en.contains("[SILENT-LOSS]"))
                .map(|n| (n.severity, format!("{} | {}", n.title_en, n.body_en))),
        );
    }
    out
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod real_subscription_tests;
