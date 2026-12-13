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
    evaluate_security_invariants, evaluate_subscription_defense, simulate_counterfactual_compromise,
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
use models_and_ledger::{MIN_LIVE_PROBE_COOLDOWN_MS, EMBEDDED_ATTACK_PATH_CATALOG_JSON, EMBEDDED_GOVERNANCE_SECURITY_RULES_JSON, EmbeddedSecurityRulePolicy, embedded_security_rule_policies, find_embedded_security_rule_policy, is_safe_governance_token, StoredHotCausalContext, ShieldLedger, default_skew_ms, default_max_lag, default_observer_window, default_poll_interval, default_true, is_valid_var_approval_id, is_wildcard_target, is_valid_subscription_id, json_no_store, classify_node_kind, prop_bool, prop_str, prop_f64, route_channels, evaluate_and_record, };
#[allow(unused_imports)]
use shield_http_handlers::{handle_catalog, handle_evaluate, handle_project_azure, handle_get_assessment, handle_summary, handle_collect_live, AutonomousCycleHttpRequest, handle_hot_causal_autonomous_cycle, AdversarialEvalHttpRequest, handle_hot_causal_adversarial_eval, McpAuditRequest, TaintCheckRequest, handle_eventgrid_delta, handle_ingest_multi_surface, handle_mcp_audit};
mod agentic_breakout_ledger;
mod dynamic_rules_routes;
pub use dynamic_rules_routes::spawn_initial_operator_projection_sync;
pub mod dynamic_rules_runtime;
mod handlers_core;
pub mod threat_intel_cycle;
mod invariant_alert_bridge;
mod ontology_causal_hot_bridge;
mod shield_persistence_and_discovery;
pub use shield_persistence_and_discovery::spawn_sensor_silence_watchdog_if_enabled;
pub mod uami_pool_persistence_and_scheduler;
mod uami_pool_routes;
pub use uami_pool_persistence_and_scheduler::spawn_arg_uami_pool_scheduler_if_enabled;
#[allow(unused_imports)]
pub use handlers_core::{build_subscription_shield_routes};
#[allow(unused_imports)]
use handlers_core::{handle_taint_check, handle_list_exemptions, handle_revoke_exemption, handle_sync_exemptions, handle_list_rule_candidates, handle_register_rule_candidate, handle_promote_rule_candidate, now_unix_ms_clamped, validate_predict_request_inputs, handle_hot_causal_predict, handle_hot_causal_verify_probes, handle_hot_causal_settle, handle_hot_causal_summary, handle_hot_causal_subscription_detail};

#[cfg(test)]
mod tests;
