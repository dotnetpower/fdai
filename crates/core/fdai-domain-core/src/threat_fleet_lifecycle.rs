// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-Subscription Fleet Threat Coverage, Independent Effect Verification,
//! and Shadow-to-A3-E Promotion/Recall Lifecycle (Wave 6).
//!
//! Enforces FDAI Constitution Principles 2, 5, 7, and 8 across 50-256+ subscriptions:
//! - Conservative worst-case fleet aggregation (1 blindspot across 50 subscriptions never hides behind averages)
//! - Deterministic live telemetry mapping from Shield/DB/Upstream observations into all 15 threat trends
//! - 3-party identity separation for post-action independent effect verification (`observer != executor != approver`)
//! - Shadow -> Canary -> Active A3-E promotion gate where recall / regression demotion always overrides operator overrides

#![forbid(unsafe_code)]

use crate::threat_coverage_control_plane::{
    build_trend_coverage_entry, project_full_15_trend_matrix, AutonomyClass,
    CoverageMatrixSummary, TrendCoverageEntry, CANONICAL_SECURITY_ACTION_TYPES,
    ThreatTrendSpec, CANONICAL_THREAT_TRENDS,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical subset of reversible security actions eligible for standing emergency authorization (A3-E).
/// A strict subset of `CANONICAL_SECURITY_ACTION_TYPES`. It only serves simulations: the isolated
/// executor refuses every standing authorization.
pub const A3_E_PROMOTABLE_SECURITY_ACTIONS: &[&str] = &[
    "remediate.revoke-entra-sessions",
    "remediate.remove-rogue-app-credential",
    "remediate.revoke-oauth-consent",
    "remediate.block-ca-named-location",
    "remediate.restrict-network-access",
    "remediate.kubernetes-network-policy",
    "remediate.rotate-secret",
    "remediate.deploy-security-sensor",
    "remediate.enforce-ca-mfa-policy",
    "remediate.enforce-edr-hardening-policy",
    "tool.mde-isolate-machine",
];

/// Compact telemetry snapshot for one monitored subscription extracted from live collectors or DB.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveShieldTelemetryInput {
    pub subscription_id: String,
    pub business_service_id: String,
    pub snapshot_age_secs: u64,
    pub resource_count: u64,
    pub role_binding_count: u64,
    pub nsg_exposure_count: u64,
    pub activity_signal_count: u64,
    pub entra_graph_observed: bool,
    pub entra_la_observed: bool,
    pub defender_xdr_observed: bool,
    pub l7_waf_observed: bool,
    pub ddos_observed: bool,
    pub dataplane_pii_observed: bool,
    pub healthy_sensor_count: u64,
    pub expected_sensor_count: u64,
    pub active_dynamic_rule_count: u64,
    pub cleanroom_dr_verified: bool,
    pub ai_mlbom_verified: bool,
    pub cicd_perimeter_observed: bool,
    pub edge_gateway_observed: bool,
    pub telemetry_source: String,
}

/// Per-subscription conservative 15-trend coverage rollup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionThreatRollup {
    pub subscription_id: String,
    pub telemetry_source: String,
    pub snapshot_age_secs: u64,
    pub summary: CoverageMatrixSummary,
}

/// Fleet-wide rollup across 1..256+ monitored subscriptions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetThreatCoverageSummary {
    pub subscriptions_monitored: usize,
    pub telemetry_mode: String,
    pub conservative_worst_case_enforced: bool,
    pub fleet_verified_trends: usize,
    pub fleet_degraded_trends: usize,
    pub fleet_blindspot_trends: usize,
    pub subscriptions_with_blindspots: usize,
    pub subscriptions_with_stale_signals: usize,
}

/// Complete fleet projection combining per-subscription rollups and worst-case 15-trend matrix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetThreatCoverageMatrix {
    pub fleet_summary: FleetThreatCoverageSummary,
    pub summary: CoverageMatrixSummary,
    pub entries: Vec<TrendCoverageEntry>,
    pub per_subscription_rollups: Vec<SubscriptionThreatRollup>,
}

/// Lifecycle state for a security ActionType under Constitution Principle 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionLifecycleMode {
    Shadow,
    Canary,
    ActiveA3E,
}

/// Authoritative input to verify post-action operational effect (Constitution Principle 8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectVerificationInput {
    pub execution_id: String,
    pub action_type: String,
    pub requester_id: String,
    pub approver_id: String,
    pub executor_id: String,
    pub observer_id: String,
    pub dispatch_succeeded: bool,
    pub independent_post_observation_confirmed: bool,
    pub slo_regressed: bool,
    pub freshness_lag_secs: u64,
    pub max_freshness_secs: u64,
    pub observation_source: String,
}

/// Deterministic verdict for post-action independent effect verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectVerificationStatus {
    VerifiedEffect,
    PendingIndependentObservation,
    EffectFailedRollbackRequired,
    IdentitySeparationViolation,
    UnknownActionDenied,
}

/// Audited independent effect verification verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectVerificationVerdict {
    pub execution_id: String,
    pub action_type: String,
    pub status: EffectVerificationStatus,
    pub effect_verified: bool,
    pub auto_rollback_required: bool,
    pub dispatch_is_not_effect_success: bool,
    pub three_party_separated: bool,
    pub reason: String,
}

/// Input to evaluate Shadow -> Canary -> Active A3-E promotion or immediate recall demotion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionGateInput {
    pub action_type: String,
    pub current_mode: ActionLifecycleMode,
    pub target_mode: ActionLifecycleMode,
    pub verified_independent_effects: u64,
    pub min_required_effects: u64,
    pub unverified_regressions: u64,
    pub recall_triggered: bool,
    pub regression_detected: bool,
    pub operator_override_requested: bool,
    pub dry_run_passed: bool,
    pub rollback_tested: bool,
    pub human_approver_id: String,
    pub executor_id: String,
}

/// Deterministic promotion/demotion verdict enforcing recall-over-override precedence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionGateVerdict {
    pub action_type: String,
    pub granted: bool,
    pub resulting_mode: ActionLifecycleMode,
    pub recall_overrode_operator: bool,
    pub execution_authority: bool,
    pub reason: String,
}

#[must_use]
pub fn is_canonical_security_action(action_type: &str) -> bool {
    let trimmed = action_type.trim();
    CANONICAL_SECURITY_ACTION_TYPES
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(trimmed))
}

#[must_use]
pub fn is_a3_e_promotable_security_action(action_type: &str) -> bool {
    let trimmed = action_type.trim();
    A3_E_PROMOTABLE_SECURITY_ACTIONS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(trimmed))
}

fn non_empty_trimmed(s: &str) -> Option<&str> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

fn source_label(base: &str, surface: &str, connected: bool) -> String {
    if !connected {
        String::from("unobserved")
    } else if base.trim().is_empty() {
        format!("live:{surface}")
    } else {
        format!("{}:{surface}", base.trim())
    }
}

/// Deterministically projects one subscription's live telemetry into all 15 canonical threat trends.
/// Never fabricates coverage: unconfigured/unconnected surfaces remain `BlindspotUnknown`, and stale
/// or partial surfaces become `DegradedStale`.
#[must_use]
pub fn derive_15_trend_entries_from_live_telemetry(
    input: &LiveShieldTelemetryInput,
    max_freshness_secs: u64,
) -> (Vec<TrendCoverageEntry>, CoverageMatrixSummary) {
    let sub = if input.subscription_id.trim().is_empty() {
        "unassigned_subscription"
    } else {
        input.subscription_id.trim()
    };
    let svc = input.business_service_id.trim();
    let max_lag = max_freshness_secs.max(1);
    let lag = input.snapshot_age_secs;
    let total_resources = input.resource_count;
    let base_src = input.telemetry_source.trim();

    let identity_assets = input
        .role_binding_count
        .max(if input.entra_graph_observed { 1 } else { 0 });
    let sensor_total = input.expected_sensor_count.max(input.healthy_sensor_count);
    let xdr_assets = if input.defender_xdr_observed {
        total_resources.max(1)
    } else {
        0
    };
    let waf_assets = if input.l7_waf_observed || input.ddos_observed {
        total_resources.max(1)
    } else {
        0
    };
    let pii_assets = if input.dataplane_pii_observed {
        total_resources.max(1)
    } else {
        0
    };

    let raw_entries = vec![
        build_trend_coverage_entry(
            "T01",
            sub,
            svc,
            input.entra_graph_observed && input.entra_la_observed,
            identity_assets,
            identity_assets,
            lag,
            max_lag,
            &source_label(
                base_src,
                "entra_graph+la",
                input.entra_graph_observed && input.entra_la_observed,
            ),
        ),
        build_trend_coverage_entry(
            "T02",
            sub,
            svc,
            input.expected_sensor_count > 0,
            input.healthy_sensor_count,
            sensor_total,
            lag,
            max_lag,
            &source_label(base_src, "sensor_heartbeats", input.expected_sensor_count > 0),
        ),
        build_trend_coverage_entry(
            "T03",
            sub,
            svc,
            input.defender_xdr_observed && total_resources > 0,
            xdr_assets,
            total_resources,
            lag,
            max_lag,
            &source_label(
                base_src,
                "defender_xdr+arg",
                input.defender_xdr_observed && total_resources > 0,
            ),
        ),
        build_trend_coverage_entry(
            "T04",
            sub,
            svc,
            input.defender_xdr_observed && input.entra_graph_observed,
            xdr_assets,
            total_resources.max(xdr_assets),
            lag,
            max_lag,
            &source_label(
                base_src,
                "xdr+identity_rotation",
                input.defender_xdr_observed && input.entra_graph_observed,
            ),
        ),
        build_trend_coverage_entry(
            "T05",
            sub,
            svc,
            (input.l7_waf_observed || input.nsg_exposure_count > 0) && total_resources > 0,
            if input.l7_waf_observed {
                total_resources
            } else {
                input.nsg_exposure_count.min(total_resources)
            },
            total_resources,
            lag,
            max_lag,
            &source_label(
                base_src,
                "nsg+egress_telemetry",
                (input.l7_waf_observed || input.nsg_exposure_count > 0) && total_resources > 0,
            ),
        ),
        build_trend_coverage_entry(
            "T06",
            sub,
            svc,
            input.cicd_perimeter_observed,
            if input.cicd_perimeter_observed { 1 } else { 0 },
            if input.cicd_perimeter_observed { 1 } else { 0 },
            lag,
            max_lag,
            &source_label(base_src, "cicd_edge_federation", input.cicd_perimeter_observed),
        ),
        build_trend_coverage_entry(
            "T07",
            sub,
            svc,
            input.cleanroom_dr_verified,
            if input.cleanroom_dr_verified { 1 } else { 0 },
            if input.cleanroom_dr_verified { 1 } else { 0 },
            lag,
            max_lag,
            &source_label(base_src, "cleanroom_dr_ledger", input.cleanroom_dr_verified),
        ),
        build_trend_coverage_entry(
            "T08",
            sub,
            svc,
            input.entra_graph_observed,
            identity_assets,
            identity_assets,
            lag,
            max_lag,
            &source_label(base_src, "entra_oauth_graph", input.entra_graph_observed),
        ),
        build_trend_coverage_entry(
            "T09",
            sub,
            svc,
            input.entra_graph_observed,
            identity_assets,
            identity_assets,
            lag,
            max_lag,
            &source_label(base_src, "entra_ca_mfa_graph", input.entra_graph_observed),
        ),
        // The numbers follow `CANONICAL_THREAT_TRENDS`: each threat reads the records that can show it.
        build_trend_coverage_entry(
            "T10",
            sub,
            svc,
            input.entra_graph_observed && input.entra_la_observed,
            identity_assets,
            identity_assets,
            lag,
            max_lag,
            &source_label(
                base_src,
                "entra_graph+la",
                input.entra_graph_observed && input.entra_la_observed,
            ),
        ),
        build_trend_coverage_entry(
            "T11",
            sub,
            svc,
            input.defender_xdr_observed && input.expected_sensor_count > 0,
            input.healthy_sensor_count,
            sensor_total,
            lag,
            max_lag,
            &source_label(
                base_src,
                "defender_edr_heartbeat",
                input.defender_xdr_observed && input.expected_sensor_count > 0,
            ),
        ),
        build_trend_coverage_entry(
            "T12",
            sub,
            svc,
            input.cicd_perimeter_observed && input.defender_xdr_observed,
            if input.cicd_perimeter_observed && input.defender_xdr_observed {
                total_resources.max(1)
            } else {
                0
            },
            total_resources.max(1),
            lag,
            max_lag,
            &source_label(
                base_src,
                "updater_supply_chain",
                input.cicd_perimeter_observed && input.defender_xdr_observed,
            ),
        ),
        build_trend_coverage_entry(
            "T13",
            sub,
            svc,
            input.ai_mlbom_verified,
            if input.ai_mlbom_verified { 1 } else { 0 },
            if input.ai_mlbom_verified { 1 } else { 0 },
            lag,
            max_lag,
            &source_label(base_src, "ai_mlbom_redteam_gate", input.ai_mlbom_verified),
        ),
        build_trend_coverage_entry(
            "T14",
            sub,
            svc,
            input.edge_gateway_observed && (input.l7_waf_observed || input.ddos_observed),
            waf_assets,
            total_resources.max(waf_assets),
            lag,
            max_lag,
            &source_label(
                base_src,
                "edge_waf_ddos_federation",
                input.edge_gateway_observed && (input.l7_waf_observed || input.ddos_observed),
            ),
        ),
        build_trend_coverage_entry(
            "T15",
            sub,
            svc,
            input.dataplane_pii_observed,
            pii_assets,
            total_resources.max(pii_assets),
            lag,
            max_lag,
            &source_label(base_src, "dataplane_dlp_purview", input.dataplane_pii_observed),
        ),
    ];

    project_full_15_trend_matrix(sub, &raw_entries)
}

/// Aggregates 0..256+ subscriptions into one conservative worst-case fleet 15-trend matrix.
/// Constitutional Guarantee: if 49 subscriptions are `VerifiedCovered` and 1 subscription is
/// `BlindspotUnknown` (or `DegradedStale`) for trend Tk, the fleet status for Tk is strictly
/// `BlindspotUnknown` (or `DegradedStale`) so blind spots are never hidden by averages.
#[must_use]
pub fn aggregate_fleet_15_trend_matrix(
    subscriptions: &[LiveShieldTelemetryInput],
    default_subscription_id: &str,
    max_freshness_secs: u64,
) -> FleetThreatCoverageMatrix {
    if subscriptions.is_empty() {
        let (entries, summary) = project_full_15_trend_matrix(default_subscription_id, &[]);
        return FleetThreatCoverageMatrix {
            fleet_summary: FleetThreatCoverageSummary {
                subscriptions_monitored: 0,
                telemetry_mode: String::from("unobserved_empty_fleet"),
                conservative_worst_case_enforced: true,
                fleet_verified_trends: summary.verified_count,
                fleet_degraded_trends: summary.degraded_count,
                fleet_blindspot_trends: summary.blindspot_count,
                subscriptions_with_blindspots: 0,
                subscriptions_with_stale_signals: 0,
            },
            summary,
            entries,
            per_subscription_rollups: Vec::new(),
        };
    }

    let mut per_subscription_rollups = Vec::with_capacity(subscriptions.len());
    let mut all_entries: Vec<TrendCoverageEntry> = Vec::with_capacity(subscriptions.len() * 15);
    let mut subs_with_blindspots = 0usize;
    let mut subs_with_stale = 0usize;
    let mut distinct_sources: BTreeSet<String> = BTreeSet::new();

    for sub_input in subscriptions {
        let (sub_entries, sub_summary) =
            derive_15_trend_entries_from_live_telemetry(sub_input, max_freshness_secs);
        if sub_summary.blindspot_count > 0 {
            subs_with_blindspots += 1;
        }
        if sub_summary.degraded_count > 0 {
            subs_with_stale += 1;
        }
        let src = if sub_input.telemetry_source.trim().is_empty() {
            String::from("live_telemetry")
        } else {
            sub_input.telemetry_source.trim().to_owned()
        };
        distinct_sources.insert(src.clone());
        per_subscription_rollups.push(SubscriptionThreatRollup {
            subscription_id: sub_input.subscription_id.clone(),
            telemetry_source: src,
            snapshot_age_secs: sub_input.snapshot_age_secs,
            summary: sub_summary,
        });
        all_entries.extend(sub_entries);
    }

    let fleet_scope = if subscriptions.len() == 1 {
        subscriptions[0].subscription_id.as_str()
    } else {
        "fleet_all_subscriptions"
    };
    let (fleet_entries, fleet_trend_summary) =
        project_full_15_trend_matrix(fleet_scope, &all_entries);

    let telemetry_mode = if distinct_sources.len() == 1 {
        distinct_sources
            .into_iter()
            .next()
            .unwrap_or_else(|| String::from("live_fleet"))
    } else {
        String::from("live_multi_source_fleet")
    };

    FleetThreatCoverageMatrix {
        fleet_summary: FleetThreatCoverageSummary {
            subscriptions_monitored: subscriptions.len(),
            telemetry_mode,
            conservative_worst_case_enforced: true,
            fleet_verified_trends: fleet_trend_summary.verified_count,
            fleet_degraded_trends: fleet_trend_summary.degraded_count,
            fleet_blindspot_trends: fleet_trend_summary.blindspot_count,
            subscriptions_with_blindspots: subs_with_blindspots,
            subscriptions_with_stale_signals: subs_with_stale,
        },
        summary: fleet_trend_summary,
        entries: fleet_entries,
        per_subscription_rollups,
    }
}

/// Constitution Principle 8: Independent authoritative post-action effect verification.
/// Enforces 3-party separation (`observer != executor && observer != approver`), rejects
/// dispatch-only claims, and requires fresh non-regressed post-state observation.
#[must_use]
pub fn verify_security_action_independent_effect(
    input: &EffectVerificationInput,
) -> EffectVerificationVerdict {
    if !is_canonical_security_action(&input.action_type) {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::UnknownActionDenied,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: false,
            reason: String::from("action_type is not registered in CANONICAL_SECURITY_ACTION_TYPES"),
        };
    }

    let Some(executor) = non_empty_trimmed(&input.executor_id) else {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::IdentitySeparationViolation,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: false,
            reason: String::from("missing executor_id for 3-party identity separation"),
        };
    };
    let Some(approver) = non_empty_trimmed(&input.approver_id) else {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::IdentitySeparationViolation,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: false,
            reason: String::from("missing approver_id for 3-party identity separation"),
        };
    };
    let Some(observer) = non_empty_trimmed(&input.observer_id) else {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::IdentitySeparationViolation,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: false,
            reason: String::from("missing independent observer_id (Constitution Principle 8)"),
        };
    };

    let separated = !observer.eq_ignore_ascii_case(executor)
        && !observer.eq_ignore_ascii_case(approver)
        && !executor.eq_ignore_ascii_case(approver)
        && non_empty_trimmed(&input.requester_id)
            .map_or(true, |req| !observer.eq_ignore_ascii_case(req));

    if !separated {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::IdentitySeparationViolation,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: false,
            reason: String::from(
                "3-party separation violated: observer, executor, approver, and requester must remain independent",
            ),
        };
    }

    if !input.dispatch_succeeded || input.slo_regressed {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::EffectFailedRollbackRequired,
            effect_verified: false,
            auto_rollback_required: true,
            dispatch_is_not_effect_success: true,
            three_party_separated: true,
            reason: if input.slo_regressed {
                String::from(
                    "post-action SLO regression detected by independent observer; auto-rollback required",
                )
            } else {
                String::from("execution dispatch failed; auto-rollback required")
            },
        };
    }

    let fresh = input.max_freshness_secs > 0 && input.freshness_lag_secs <= input.max_freshness_secs;
    if !input.independent_post_observation_confirmed
        || !fresh
        || non_empty_trimmed(&input.observation_source).is_none()
    {
        return EffectVerificationVerdict {
            execution_id: input.execution_id.clone(),
            action_type: input.action_type.clone(),
            status: EffectVerificationStatus::PendingIndependentObservation,
            effect_verified: false,
            auto_rollback_required: false,
            dispatch_is_not_effect_success: true,
            three_party_separated: true,
            reason: String::from(
                "dispatch succeeded, but fresh authoritative post-state observation is not yet confirmed",
            ),
        };
    }

    EffectVerificationVerdict {
        execution_id: input.execution_id.clone(),
        action_type: input.action_type.clone(),
        status: EffectVerificationStatus::VerifiedEffect,
        effect_verified: true,
        auto_rollback_required: false,
        dispatch_is_not_effect_success: true,
        three_party_separated: true,
        reason: format!(
            "independent post-state effect verified by {} via {}",
            observer,
            input.observation_source.trim()
        ),
    }
}

/// Constitution Principle 7: Shadow -> Canary -> Active A3-E promotion & recall-over-override gate.
/// Recall or regression demotion ALWAYS overrides any operator override and forces `Shadow`.
#[must_use]
pub fn evaluate_security_action_promotion_gate(input: &PromotionGateInput) -> PromotionGateVerdict {
    if !is_canonical_security_action(&input.action_type) {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: ActionLifecycleMode::Shadow,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from("action_type is not registered in CANONICAL_SECURITY_ACTION_TYPES"),
        };
    }

    if input.recall_triggered || input.regression_detected || input.unverified_regressions > 0 {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: ActionLifecycleMode::Shadow,
            recall_overrode_operator: input.operator_override_requested,
            execution_authority: false,
            reason: String::from(
                "recall or regression demotion takes precedence over operator override; action forced to Shadow",
            ),
        };
    }

    let Some(approver) = non_empty_trimmed(&input.human_approver_id) else {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from("attributed human_approver_id is required for promotion"),
        };
    };
    let Some(executor) = non_empty_trimmed(&input.executor_id) else {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from("distinct executor_id is required for promotion"),
        };
    };
    if approver.eq_ignore_ascii_case(executor) {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from("human_approver_id and executor_id MUST remain distinct"),
        };
    }

    if matches!(input.target_mode, ActionLifecycleMode::ActiveA3E)
        && !is_a3_e_promotable_security_action(&input.action_type)
    {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from("action_type is not eligible for Active A3-E standing authorization"),
        };
    }

    if !input.dry_run_passed || !input.rollback_tested {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: String::from(
                "dry_run_passed and rollback_tested safeguards MUST hold before promotion",
            ),
        };
    }

    let min_req = input.min_required_effects.max(1);
    if !input.operator_override_requested && input.verified_independent_effects < min_req {
        return PromotionGateVerdict {
            action_type: input.action_type.clone(),
            granted: false,
            resulting_mode: input.current_mode,
            recall_overrode_operator: false,
            execution_authority: false,
            reason: format!(
                "insufficient verified independent effect evidence ({}/{})",
                input.verified_independent_effects, min_req
            ),
        };
    }

    PromotionGateVerdict {
        action_type: input.action_type.clone(),
        granted: true,
        resulting_mode: input.target_mode,
        recall_overrode_operator: false,
        execution_authority: false,
        reason: if input.operator_override_requested {
            format!(
                "attributed operator override promoted action to {:?}",
                input.target_mode
            )
        } else {
            format!("gate evidence verified; action promoted to {:?}", input.target_mode)
        },
    }
}

/// The threat that a wave evaluation is about, by name, so a renumbered catalog cannot point the
/// handoff at another threat. A check of a new detection rule is about no single threat.
fn trend_of_wave(kind: &str) -> Option<&'static ThreatTrendSpec> {
    let slug = match kind {
        "a3e_envelope" | "mfa_ca_drift" => "mfa_ca_policy_bypass_drift",
        "oauth_grant" => "malicious_oauth_app_consent_abuse",
        "helpdesk_reset" => "helpdesk_social_engineering_reset",
        "identity_effect" => "identity_session_token_hijack",
        "sensor_gap" => "security_visibility_sensor_gap",
        "kev_sla" => "exposed_kev_emergency_patch_sla",
        "post_patch" => "post_patch_persistence_secret_rotation",
        "edr_tamper" => "edr_tamper_byovd_defense_evasion",
        "egress_beacon" => "covert_c2_beacon_k8s_egress",
        "updater_drift" => "supply_chain_updater_egress_tamper",
        "dlp_exfil" => "cloud_data_exfiltration_dlp_gap",
        "cleanroom_dr" | "recovery_separation" => "ransomware_backup_cleanroom_dr",
        "ai_mlbom" | "ai_redteam" => "ai_mcp_agent_governance_mlbom",
        "dev_endpoint" | "cicd_audit" => "developer_cicd_and_endpoint_perimeter",
        "edge_appliance" => "onprem_edge_persistence_bootkit_boundary",
        _ => return None,
    };
    CANONICAL_THREAT_TRENDS.iter().find(|t| t.slug == slug)
}

/// Builds a canonical Pantheon handoff metadata envelope for any wave evaluation kind. Without a
/// matching threat the envelope names none and leaves every action to a person.
#[must_use]
pub fn build_pantheon_handoff_for_wave(kind: &str) -> BTreeMap<&'static str, serde_json::Value> {
    let spec = trend_of_wave(kind);
    let autonomy = spec.map_or(AutonomyClass::A3H, |t| t.default_autonomy);
    let mut map = BTreeMap::new();
    map.insert("trend_id", serde_json::json!(spec.map(|t| t.trend_id)));
    map.insert("slug", serde_json::json!(spec.map(|t| t.slug)));
    map.insert("ownership_layer", serde_json::json!(spec.map(|t| t.ownership_layer)));
    map.insert("primary_agents", serde_json::json!(spec.map_or(&[][..], |t| t.primary_agents)));
    map.insert("default_autonomy", serde_json::json!(autonomy));
    map.insert("execution_path", serde_json::json!(spec.map(|t| t.execution_path)));
    map.insert(
        "requires_independent_effect_check",
        serde_json::json!(spec.is_none_or(|t| t.requires_independent_effect_check)),
    );
    map.insert(
        "a3_e_eligible_default",
        serde_json::json!(matches!(autonomy, AutonomyClass::A3E)),
    );
    map.insert("expected_independent_observer", serde_json::json!("Heimdall"));
    map.insert("execution_authority", serde_json::json!(false));
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threat_coverage_control_plane::EpistemicCoverageState;

    fn fully_observed_sub(id: &str) -> LiveShieldTelemetryInput {
        LiveShieldTelemetryInput {
            subscription_id: String::from(id),
            business_service_id: String::from("payments-core"),
            snapshot_age_secs: 45,
            resource_count: 120,
            role_binding_count: 35,
            nsg_exposure_count: 12,
            activity_signal_count: 40,
            entra_graph_observed: true,
            entra_la_observed: true,
            defender_xdr_observed: true,
            l7_waf_observed: true,
            ddos_observed: true,
            dataplane_pii_observed: true,
            healthy_sensor_count: 8,
            expected_sensor_count: 8,
            active_dynamic_rule_count: 14,
            cleanroom_dr_verified: true,
            ai_mlbom_verified: true,
            cicd_perimeter_observed: true,
            edge_gateway_observed: true,
            telemetry_source: String::from("live_shield_ledger"),
        }
    }

    #[test]
    fn a3_e_promotable_actions_are_strict_subset_of_canonical_18_actions() {
        assert_eq!(A3_E_PROMOTABLE_SECURITY_ACTIONS.len(), 11);
        for action in A3_E_PROMOTABLE_SECURITY_ACTIONS {
            assert!(
                is_canonical_security_action(action),
                "A3-E action {action} missing from CANONICAL_SECURITY_ACTION_TYPES"
            );
        }
    }

    #[test]
    fn fleet_50_subscriptions_never_hides_single_blindspot_behind_averages() {
        let mut subs: Vec<LiveShieldTelemetryInput> = (1..=49)
            .map(|i| fully_observed_sub(&format!("sub-{i:03}")))
            .collect();
        let mut blind_sub = fully_observed_sub("sub-050");
        blind_sub.entra_graph_observed = false;
        blind_sub.dataplane_pii_observed = false;
        subs.push(blind_sub);

        let matrix = aggregate_fleet_15_trend_matrix(&subs, "fleet", 300);
        assert_eq!(matrix.fleet_summary.subscriptions_monitored, 50);
        assert_eq!(matrix.fleet_summary.subscriptions_with_blindspots, 1);
        assert_eq!(matrix.entries.len(), 15);
        assert!(matrix.fleet_summary.conservative_worst_case_enforced);

        let t01 = matrix.entries.iter().find(|e| e.trend_id == "T01").unwrap();
        let t08 = matrix.entries.iter().find(|e| e.trend_id == "T08").unwrap();
        let t15 = matrix.entries.iter().find(|e| e.trend_id == "T15").unwrap();
        let t02 = matrix.entries.iter().find(|e| e.trend_id == "T02").unwrap();
        assert_eq!(t01.coverage_state, EpistemicCoverageState::BlindspotUnknown);
        assert_eq!(t08.coverage_state, EpistemicCoverageState::BlindspotUnknown);
        assert_eq!(t15.coverage_state, EpistemicCoverageState::BlindspotUnknown);
        assert_eq!(t02.coverage_state, EpistemicCoverageState::VerifiedCovered);
    }

    #[test]
    fn each_threat_is_judged_by_the_records_that_can_show_it() {
        let source_of = |slug: &str| {
            let matrix = aggregate_fleet_15_trend_matrix(&[fully_observed_sub("sub")], "sub", 300);
            let id = CANONICAL_THREAT_TRENDS.iter().find(|t| t.slug == slug).unwrap().trend_id;
            matrix.entries.into_iter().find(|e| e.trend_id == id).unwrap().evidence_source
        };
        for (slug, surface) in [
            ("helpdesk_social_engineering_reset", "entra_graph+la"),
            ("edr_tamper_byovd_defense_evasion", "defender_edr_heartbeat"),
            ("supply_chain_updater_egress_tamper", "updater_supply_chain"),
            ("ai_mcp_agent_governance_mlbom", "ai_mlbom_redteam_gate"),
            ("onprem_edge_persistence_bootkit_boundary", "edge_waf_ddos_federation"),
            ("cloud_data_exfiltration_dlp_gap", "dataplane_dlp_purview"),
        ] {
            assert_eq!(source_of(slug), format!("live_shield_ledger:{surface}"), "{slug}");
        }
    }

    #[test]
    fn a_handoff_names_the_threat_that_was_checked() {
        for (kind, trend_id, slug, may_act_alone) in [
            ("a3e_envelope", "T09", "mfa_ca_policy_bypass_drift", true),
            ("mfa_ca_drift", "T09", "mfa_ca_policy_bypass_drift", true),
            ("oauth_grant", "T08", "malicious_oauth_app_consent_abuse", true),
            ("helpdesk_reset", "T10", "helpdesk_social_engineering_reset", true),
            ("identity_effect", "T01", "identity_session_token_hijack", true),
            ("sensor_gap", "T02", "security_visibility_sensor_gap", false),
            ("kev_sla", "T03", "exposed_kev_emergency_patch_sla", true),
            ("post_patch", "T04", "post_patch_persistence_secret_rotation", true),
            ("edr_tamper", "T11", "edr_tamper_byovd_defense_evasion", true),
            ("egress_beacon", "T05", "covert_c2_beacon_k8s_egress", true),
            ("updater_drift", "T12", "supply_chain_updater_egress_tamper", true),
            ("dlp_exfil", "T15", "cloud_data_exfiltration_dlp_gap", true),
            ("cleanroom_dr", "T07", "ransomware_backup_cleanroom_dr", false),
            ("recovery_separation", "T07", "ransomware_backup_cleanroom_dr", false),
            ("ai_mlbom", "T13", "ai_mcp_agent_governance_mlbom", false),
            ("ai_redteam", "T13", "ai_mcp_agent_governance_mlbom", false),
            ("dev_endpoint", "T06", "developer_cicd_and_endpoint_perimeter", true),
            ("cicd_audit", "T06", "developer_cicd_and_endpoint_perimeter", true),
            ("edge_appliance", "T14", "onprem_edge_persistence_bootkit_boundary", false),
        ] {
            let handoff = build_pantheon_handoff_for_wave(kind);
            assert_eq!((&handoff["trend_id"], &handoff["slug"]), (&trend_id.into(), &slug.into()), "{kind}");
            assert_eq!(handoff["a3_e_eligible_default"], may_act_alone, "{kind}");
            assert_eq!(handoff["execution_authority"], false, "{kind}");
        }
        for kind in ["living_rule", "unknown"] {
            let handoff = build_pantheon_handoff_for_wave(kind);
            assert!(handoff["trend_id"].is_null() && handoff["slug"].is_null(), "{kind}");
            assert_eq!(handoff["default_autonomy"], "autonomy.a3_h", "{kind}");
            assert_eq!(handoff["requires_independent_effect_check"], true, "{kind}");
        }
    }

    #[test]
    fn active_detection_rules_alone_do_not_cover_data_leaks() {
        let mut sub = fully_observed_sub("sub");
        sub.dataplane_pii_observed = false;
        let matrix = aggregate_fleet_15_trend_matrix(&[sub], "sub", 300);
        let t15 = matrix.entries.iter().find(|e| e.trend_id == "T15").unwrap();
        assert_eq!(t15.coverage_state, EpistemicCoverageState::BlindspotUnknown);
    }

    #[test]
    fn stale_snapshot_degrades_all_15_trends_even_when_all_surfaces_connected() {
        let mut sub = fully_observed_sub("sub-stale");
        sub.snapshot_age_secs = 900;
        let matrix = aggregate_fleet_15_trend_matrix(&[sub], "sub-stale", 300);
        assert_eq!(matrix.summary.verified_count, 0);
        assert_eq!(matrix.summary.degraded_count, 15);
        assert_eq!(matrix.fleet_summary.subscriptions_with_stale_signals, 1);
    }

    #[test]
    fn independent_effect_verification_enforces_three_party_separation_and_observation() {
        let self_check = verify_security_action_independent_effect(&EffectVerificationInput {
            execution_id: String::from("exec-1"),
            action_type: String::from("remediate.revoke-oauth-consent"),
            requester_id: String::from("ops-user"),
            approver_id: String::from("sec-approver"),
            executor_id: String::from("Thor"),
            observer_id: String::from("Thor"),
            dispatch_succeeded: true,
            independent_post_observation_confirmed: true,
            slo_regressed: false,
            freshness_lag_secs: 10,
            max_freshness_secs: 300,
            observation_source: String::from("entra_graph_readback"),
        });
        assert_eq!(
            self_check.status,
            EffectVerificationStatus::IdentitySeparationViolation
        );
        assert!(!self_check.effect_verified);

        let approver_collusion = verify_security_action_independent_effect(&EffectVerificationInput {
            execution_id: String::from("exec-1b"),
            action_type: String::from("remediate.revoke-oauth-consent"),
            requester_id: String::from("ops-user"),
            approver_id: String::from("sec-approver"),
            executor_id: String::from("Thor"),
            observer_id: String::from("sec-approver"),
            dispatch_succeeded: true,
            independent_post_observation_confirmed: true,
            slo_regressed: false,
            freshness_lag_secs: 10,
            max_freshness_secs: 300,
            observation_source: String::from("entra_graph_readback"),
        });
        assert_eq!(
            approver_collusion.status,
            EffectVerificationStatus::IdentitySeparationViolation
        );

        let dispatch_only = verify_security_action_independent_effect(&EffectVerificationInput {
            execution_id: String::from("exec-2"),
            action_type: String::from("remediate.revoke-oauth-consent"),
            requester_id: String::from("ops-user"),
            approver_id: String::from("sec-approver"),
            executor_id: String::from("Thor"),
            observer_id: String::from("Heimdall"),
            dispatch_succeeded: true,
            independent_post_observation_confirmed: false,
            slo_regressed: false,
            freshness_lag_secs: 10,
            max_freshness_secs: 300,
            observation_source: String::from("entra_graph_readback"),
        });
        assert_eq!(
            dispatch_only.status,
            EffectVerificationStatus::PendingIndependentObservation
        );
        assert!(!dispatch_only.effect_verified);

        let ok = verify_security_action_independent_effect(&EffectVerificationInput {
            execution_id: String::from("exec-3"),
            action_type: String::from("remediate.revoke-oauth-consent"),
            requester_id: String::from("ops-user"),
            approver_id: String::from("sec-approver"),
            executor_id: String::from("Thor"),
            observer_id: String::from("Heimdall"),
            dispatch_succeeded: true,
            independent_post_observation_confirmed: true,
            slo_regressed: false,
            freshness_lag_secs: 15,
            max_freshness_secs: 300,
            observation_source: String::from("entra_graph_readback"),
        });
        assert_eq!(ok.status, EffectVerificationStatus::VerifiedEffect);
        assert!(ok.effect_verified);
        assert!(ok.three_party_separated);
    }

    #[test]
    fn promotion_gate_enforces_recall_over_operator_override_and_a3e_allowlist() {
        let recalled = evaluate_security_action_promotion_gate(&PromotionGateInput {
            action_type: String::from("remediate.revoke-oauth-consent"),
            current_mode: ActionLifecycleMode::ActiveA3E,
            target_mode: ActionLifecycleMode::ActiveA3E,
            verified_independent_effects: 10,
            min_required_effects: 3,
            unverified_regressions: 0,
            recall_triggered: true,
            regression_detected: false,
            operator_override_requested: true,
            dry_run_passed: true,
            rollback_tested: true,
            human_approver_id: String::from("owner-alice"),
            executor_id: String::from("Thor"),
        });
        assert!(!recalled.granted);
        assert_eq!(recalled.resulting_mode, ActionLifecycleMode::Shadow);
        assert!(recalled.recall_overrode_operator);

        let non_a3e = evaluate_security_action_promotion_gate(&PromotionGateInput {
            action_type: String::from("remediate.enforce-ai-mcp-guardrail"),
            current_mode: ActionLifecycleMode::Canary,
            target_mode: ActionLifecycleMode::ActiveA3E,
            verified_independent_effects: 5,
            min_required_effects: 3,
            unverified_regressions: 0,
            recall_triggered: false,
            regression_detected: false,
            operator_override_requested: false,
            dry_run_passed: true,
            rollback_tested: true,
            human_approver_id: String::from("owner-alice"),
            executor_id: String::from("Thor"),
        });
        assert!(!non_a3e.granted);
        assert_eq!(non_a3e.resulting_mode, ActionLifecycleMode::Canary);

        let promoted = evaluate_security_action_promotion_gate(&PromotionGateInput {
            action_type: String::from("remediate.revoke-oauth-consent"),
            current_mode: ActionLifecycleMode::Canary,
            target_mode: ActionLifecycleMode::ActiveA3E,
            verified_independent_effects: 4,
            min_required_effects: 3,
            unverified_regressions: 0,
            recall_triggered: false,
            regression_detected: false,
            operator_override_requested: false,
            dry_run_passed: true,
            rollback_tested: true,
            human_approver_id: String::from("owner-alice"),
            executor_id: String::from("Thor"),
        });
        assert!(promoted.granted);
        assert_eq!(promoted.resulting_mode, ActionLifecycleMode::ActiveA3E);
    }
}
