// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Constitutional Security Control Plane (Wave 0).
//!
//! Grounds all 15 cloud threat trends in FDAI's core constitutional model:
//! - Article 2: Epistemic honesty (positive coverage proof; unobserved != healthy)
//! - Article 3 & 5: Fixed 15-agent pantheon single-writer handoff contracts
//! - Article 6: Objective precedence arbitration (Security/Identity > Data/DR > SLO > Change > Efficiency > Cost)
//! - Article 7 & 8: Seven safeguards, A3-E standing emergency authorization, and Assurance Twin pre-flight check

#![forbid(unsafe_code)]

use crate::assurance_twin_core::{simulate_twin_branches, TwinBranchSpec, TwinSimulationReport};
use crate::causal_ontology::{CausalMechanismKind, CausalPolarity, DynamicalCausalEdge};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Constitutional 3-layer ownership boundary for each threat trend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatOwnershipLayer {
    /// Cloud control/data/identity/AI plane owned end-to-end by FDAI.
    NativeControlPlane,
    /// Specialized external security tool integrated via authoritative read + tool_call.
    GovernedOrchestration,
    /// Physical/endpoint perimeter outside direct FDAI execution; federated telemetry + cloud-edge containment.
    EpistemicEdgeBoundary,
}

/// Machine-readable autonomy classes aligned with Constitution Article 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyClass {
    #[serde(rename = "autonomy.a0")]
    A0,
    #[serde(rename = "autonomy.a1")]
    A1,
    #[serde(rename = "autonomy.a2")]
    A2,
    #[serde(rename = "autonomy.a3_h")]
    A3H,
    #[serde(rename = "autonomy.a3_e")]
    A3E,
    #[serde(rename = "autonomy.a4")]
    A4,
}

/// Execution path from the shared Action Ontology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionExecutionPath {
    PrNative,
    DirectApi,
    ToolCall,
    PrManual,
}

/// Positive epistemic coverage state (Article 2: missing or stale telemetry is never healthy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicCoverageState {
    VerifiedCovered,
    DegradedStale,
    BlindspotUnknown,
}

/// Static constitutional descriptor for one of the 15 threat trend domains.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThreatTrendSpec {
    pub trend_id: &'static str,
    pub slug: &'static str,
    pub ownership_layer: ThreatOwnershipLayer,
    pub primary_agents: &'static [&'static str],
    pub default_autonomy: AutonomyClass,
    pub execution_path: ActionExecutionPath,
    pub requires_independent_effect_check: bool,
}

/// Canonical 15 threat trends mapped to FDAI's 3-layer ownership model and 15-agent pantheon.
pub const CANONICAL_THREAT_TRENDS: [ThreatTrendSpec; 15] = [
    ThreatTrendSpec {
        trend_id: "T01",
        slug: "identity_session_token_hijack",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Odin", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T02",
        slug: "security_visibility_sensor_gap",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A2,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T03",
        slug: "exposed_kev_emergency_patch_sla",
        ownership_layer: ThreatOwnershipLayer::GovernedOrchestration,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Odin", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T04",
        slug: "post_patch_persistence_secret_rotation",
        ownership_layer: ThreatOwnershipLayer::GovernedOrchestration,
        primary_agents: &["Heimdall", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T05",
        slug: "covert_c2_beacon_k8s_egress",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Odin", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T06",
        slug: "developer_cicd_and_endpoint_perimeter",
        ownership_layer: ThreatOwnershipLayer::EpistemicEdgeBoundary,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::ToolCall,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T07",
        slug: "ransomware_backup_cleanroom_dr",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Loki", "Var", "Thor", "Heimdall", "Vidar", "Saga"],
        default_autonomy: AutonomyClass::A3H,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T08",
        slug: "malicious_oauth_app_consent_abuse",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Odin", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T09",
        slug: "mfa_ca_policy_bypass_drift",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T10",
        slug: "helpdesk_social_engineering_reset",
        ownership_layer: ThreatOwnershipLayer::GovernedOrchestration,
        primary_agents: &["Huginn", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::ToolCall,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T11",
        slug: "edr_tamper_byovd_defense_evasion",
        ownership_layer: ThreatOwnershipLayer::GovernedOrchestration,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T12",
        slug: "supply_chain_updater_egress_tamper",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Var", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T13",
        slug: "ai_mcp_agent_governance_mlbom",
        ownership_layer: ThreatOwnershipLayer::NativeControlPlane,
        primary_agents: &["Huginn", "Loki", "Forseti", "Mimir", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3H,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T14",
        slug: "onprem_edge_persistence_bootkit_boundary",
        ownership_layer: ThreatOwnershipLayer::EpistemicEdgeBoundary,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Var", "Thor", "Saga"],
        // FDAI controls only the cloud side of these devices, so a person decides.
        default_autonomy: AutonomyClass::A3H,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
    ThreatTrendSpec {
        trend_id: "T15",
        slug: "cloud_data_exfiltration_dlp_gap",
        ownership_layer: ThreatOwnershipLayer::GovernedOrchestration,
        primary_agents: &["Huginn", "Heimdall", "Forseti", "Thor", "Saga"],
        default_autonomy: AutonomyClass::A3E,
        execution_path: ActionExecutionPath::DirectApi,
        requires_independent_effect_check: true,
    },
];

/// Look up canonical ownership layer for a trend ID; unknown IDs fail closed to EpistemicEdgeBoundary.
#[must_use]
pub fn classify_trend_ownership_layer(trend_id: &str) -> ThreatOwnershipLayer {
    CANONICAL_THREAT_TRENDS
        .iter()
        .find(|spec| spec.trend_id.eq_ignore_ascii_case(trend_id.trim()))
        .map_or(ThreatOwnershipLayer::EpistemicEdgeBoundary, |s| s.ownership_layer)
}

/// Look up full static descriptor for a canonical trend ID.
#[must_use]
pub fn lookup_trend_spec(trend_id: &str) -> Option<&'static ThreatTrendSpec> {
    CANONICAL_THREAT_TRENDS
        .iter()
        .find(|spec| spec.trend_id.eq_ignore_ascii_case(trend_id.trim()))
}

/// Positive epistemic coverage evaluator (Article 2).
///
/// Missing, disconnected, zero-asset, or stale observations are never reported as verified covered.
#[must_use]
pub fn evaluate_epistemic_coverage_state(
    source_connected: bool,
    observed_assets: u64,
    total_assets: u64,
    freshness_lag_secs: u64,
    max_freshness_secs: u64,
) -> EpistemicCoverageState {
    if !source_connected || total_assets == 0 || observed_assets == 0 {
        return EpistemicCoverageState::BlindspotUnknown;
    }
    if observed_assets != total_assets || freshness_lag_secs > max_freshness_secs {
        return EpistemicCoverageState::DegradedStale;
    }
    EpistemicCoverageState::VerifiedCovered
}

/// Operating ontology BusinessService spine binding for a security finding or coverage cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceSpineBinding {
    pub subscription_id: String,
    pub business_service_id: String,
    pub workload_id: String,
    pub resource_id: String,
    pub slo_target_bps: u32,
    pub rto_target_secs: u64,
    pub rpo_target_secs: u64,
}

impl ServiceSpineBinding {
    #[must_use]
    pub fn is_unknown_service(&self) -> bool {
        let trimmed = self.business_service_id.trim();
        trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown_service")
    }
}

/// One cell of the CoverageCompletenessMatrix (subscription x threat trend).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrendCoverageEntry {
    pub trend_id: String,
    pub subscription_id: String,
    pub business_service_id: String,
    pub ownership_layer: ThreatOwnershipLayer,
    pub coverage_state: EpistemicCoverageState,
    pub observed_assets: u64,
    pub total_assets: u64,
    pub freshness_lag_secs: u64,
    pub max_freshness_secs: u64,
    pub evidence_source: String,
}

/// Aggregated completeness matrix summary across subscriptions and trends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageMatrixSummary {
    pub total_entries: usize,
    pub canonical_trends_present: usize,
    pub verified_count: usize,
    pub degraded_count: usize,
    pub blindspot_count: usize,
    pub coverage_pct_bps: u32,
    pub all_15_trends_verified: bool,
    pub false_healthy_blocked: bool,
}

/// Build an epistemic coverage entry with strict Article 2 invariants and `unknown_service` fallback.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_trend_coverage_entry(
    trend_id: &str,
    subscription_id: &str,
    business_service_id: &str,
    source_connected: bool,
    observed_assets: u64,
    total_assets: u64,
    freshness_lag_secs: u64,
    max_freshness_secs: u64,
    evidence_source: &str,
) -> TrendCoverageEntry {
    let normalized_service = if business_service_id.trim().is_empty() {
        String::from("unknown_service")
    } else {
        business_service_id.trim().to_string()
    };
    let ownership_layer = classify_trend_ownership_layer(trend_id);
    let coverage_state = evaluate_epistemic_coverage_state(
        source_connected,
        observed_assets,
        total_assets,
        freshness_lag_secs,
        max_freshness_secs,
    );
    TrendCoverageEntry {
        trend_id: trend_id.trim().to_ascii_uppercase(),
        subscription_id: subscription_id.trim().to_string(),
        business_service_id: normalized_service,
        ownership_layer,
        coverage_state,
        observed_assets,
        total_assets,
        freshness_lag_secs,
        max_freshness_secs,
        evidence_source: evidence_source.trim().to_string(),
    }
}

/// Summarize a `CoverageCompletenessMatrix`. Missing canonical trends are counted as blindspots.
#[must_use]
pub fn summarize_coverage_matrix(entries: &[TrendCoverageEntry]) -> CoverageMatrixSummary {
    let mut verified = 0usize;
    let mut degraded = 0usize;
    let mut blindspot = 0usize;
    let mut seen_canonical = BTreeSet::new();

    for entry in entries {
        match entry.coverage_state {
            EpistemicCoverageState::VerifiedCovered => verified += 1,
            EpistemicCoverageState::DegradedStale => degraded += 1,
            EpistemicCoverageState::BlindspotUnknown => blindspot += 1,
        }
        if lookup_trend_spec(&entry.trend_id).is_some() {
            seen_canonical.insert(entry.trend_id.as_str());
        }
    }

    let missing_canonical = CANONICAL_THREAT_TRENDS
        .len()
        .saturating_sub(seen_canonical.len());
    let effective_blindspot = blindspot.saturating_add(missing_canonical);
    let effective_total = entries.len().saturating_add(missing_canonical);
    let coverage_pct_bps = if effective_total == 0 {
        0
    } else {
        u32::try_from((verified as u128 * 10_000) / (effective_total as u128)).unwrap_or(10_000)
    };
    let all_15_trends_verified = seen_canonical.len() == CANONICAL_THREAT_TRENDS.len()
        && degraded == 0
        && effective_blindspot == 0;

    CoverageMatrixSummary {
        total_entries: entries.len(),
        canonical_trends_present: seen_canonical.len(),
        verified_count: verified,
        degraded_count: degraded,
        blindspot_count: effective_blindspot,
        coverage_pct_bps,
        all_15_trends_verified,
        false_healthy_blocked: true,
    }
}

/// Canonical Single Source of Truth (SSOT) registry of all 18 security ActionTypes proposed across
/// Waves 0-5 domain engines (13 Direct-API remediations + 5 Governed `tool_call` orchestrations).
pub const CANONICAL_SECURITY_ACTION_TYPES: &[&str] = &[
    "remediate.revoke-entra-sessions",
    "remediate.remove-rogue-app-credential",
    "remediate.revoke-oauth-consent",
    "remediate.block-ca-named-location",
    "remediate.restrict-network-access",
    "remediate.kubernetes-network-policy",
    "remediate.rotate-secret",
    "remediate.enable-backup-protection",
    "remediate.deploy-security-sensor",
    "remediate.enforce-ca-mfa-policy",
    "remediate.emergency-patch-workload",
    "remediate.enforce-edr-hardening-policy",
    "remediate.enforce-ai-mcp-guardrail",
    "tool.sync-siem-incident",
    "tool.mde-isolate-machine",
    "tool.purview-dlp-alert",
    "tool.block-cicd-deployment-and-rotate-token",
    "tool.revoke-developer-deploy-token",
];

fn coverage_severity_rank(state: EpistemicCoverageState) -> u8 {
    match state {
        EpistemicCoverageState::VerifiedCovered => 0,
        EpistemicCoverageState::DegradedStale => 1,
        EpistemicCoverageState::BlindspotUnknown => 2,
    }
}

/// Project a guaranteed complete 15-trend epistemic coverage matrix (`T01`..`T15`).
///
/// Any canonical trend omitted from `observed` is filled honestly as `BlindspotUnknown`
/// (`evidence_source = "unobserved"`). Duplicate observations for the same canonical trend merge
/// conservatively by worst-case epistemic state so partial blind spots never hide behind a
/// healthy sibling observation.
#[must_use]
pub fn project_full_15_trend_matrix(
    default_subscription_id: &str,
    observed: &[TrendCoverageEntry],
) -> (Vec<TrendCoverageEntry>, CoverageMatrixSummary) {
    let fallback_sub = if default_subscription_id.trim().is_empty() {
        "unassigned_subscription"
    } else {
        default_subscription_id.trim()
    };
    let mut by_trend: std::collections::BTreeMap<String, TrendCoverageEntry> =
        std::collections::BTreeMap::new();
    for entry in observed {
        let key = entry.trend_id.trim().to_ascii_uppercase();
        if lookup_trend_spec(&key).is_none() {
            continue;
        }
        let mut normalized = entry.clone();
        normalized.trend_id = key.clone();
        if normalized.subscription_id.trim().is_empty() {
            normalized.subscription_id = String::from(fallback_sub);
        }
        if normalized.business_service_id.trim().is_empty() {
            normalized.business_service_id = String::from("unknown_service");
        }
        match by_trend.get(&key) {
            Some(existing)
                if coverage_severity_rank(existing.coverage_state)
                    > coverage_severity_rank(normalized.coverage_state) => {}
            _ => {
                by_trend.insert(key, normalized);
            }
        }
    }

    let mut complete = Vec::with_capacity(CANONICAL_THREAT_TRENDS.len());
    for spec in CANONICAL_THREAT_TRENDS {
        if let Some(entry) = by_trend.remove(spec.trend_id) {
            complete.push(entry);
        } else {
            complete.push(build_trend_coverage_entry(
                spec.trend_id,
                fallback_sub,
                "unknown_service",
                false,
                0,
                0,
                u64::MAX,
                300,
                "unobserved",
            ));
        }
    }
    let summary = summarize_coverage_matrix(&complete);
    (complete, summary)
}

/// Constitutional Article 6 objective rank (lower numeric rank = higher constitutional precedence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum ObjectiveRank {
    SafetySecurityIdentity = 1,
    DataIntegrityRecovery = 2,
    ServiceSloRtoRpo = 3,
    ChangeSafetyContainment = 4,
    OperationalEfficiency = 5,
    CostOptimization = 6,
}

/// Odin arbitration outcome under Constitution Article 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveArbitrationOutcome {
    AllowContainment,
    AllowWithScopeGuard,
    NarrowScopeAndHil,
    DenyHardViolation,
}

/// Odin objective-precedence arbiter (Article 6: hard constraints precede soft tradeoffs).
#[must_use]
pub fn arbitrate_objective_precedence(
    security_rank: ObjectiveRank,
    competing_rank: ObjectiveRank,
    predicted_slo_impact_pct: u8,
    violates_tenant_or_safety_bound: bool,
) -> ObjectiveArbitrationOutcome {
    if violates_tenant_or_safety_bound {
        return ObjectiveArbitrationOutcome::DenyHardViolation;
    }
    if security_rank < competing_rank {
        if predicted_slo_impact_pct > 50 {
            return ObjectiveArbitrationOutcome::AllowWithScopeGuard;
        }
        return ObjectiveArbitrationOutcome::AllowContainment;
    }
    if security_rank == competing_rank && predicted_slo_impact_pct > 25 {
        return ObjectiveArbitrationOutcome::NarrowScopeAndHil;
    }
    ObjectiveArbitrationOutcome::AllowWithScopeGuard
}

/// Standing human authorization envelope for A3-E emergency mitigations (Article 8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingEmergencyEnvelope {
    pub envelope_id: String,
    pub scope_id: String,
    pub action_type: String,
    pub stop_condition: String,
    pub rollback_plan: String,
    pub approver_id: String,
    pub executor_id: String,
    pub max_blast_radius: u64,
    pub valid_until_unix_s: u64,
    pub irreversible: bool,
    pub single_operator_prod: bool,
    pub distinct_approvers: u8,
    pub precedent_or_drill_verified: bool,
    pub policy_digest: String,
}

/// Pre-flight Assurance Twin blast-radius & SLO impact estimate for a containment action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContainmentTwinPreview {
    pub action_type: String,
    pub predicted_slo_burn_pct: f64,
    pub predicted_blast_radius: u64,
    pub comparison_digest: String,
    pub execution_authority: bool,
}

/// Run an Assurance Twin counterfactual simulation before authorizing a security containment action.
///
/// The Twin never grants execution authority (`execution_authority == false`).
pub fn simulate_security_containment_twin(
    action_type: &str,
    containment_intensity: f64,
    baseline_slo_burn_pct: f64,
    coupled_dependencies: u64,
) -> Result<ContainmentTwinPreview, &'static str> {
    if !containment_intensity.is_finite() || containment_intensity <= 0.0 {
        return Err("containment_intensity must be finite and > 0");
    }
    if !baseline_slo_burn_pct.is_finite() || baseline_slo_burn_pct < 0.0 {
        return Err("baseline_slo_burn_pct must be finite and >= 0");
    }
    let edges = vec![DynamicalCausalEdge {
        from: String::from("containment_action"),
        to: String::from("service_slo_burn_pct"),
        weight: 0.35,
        polarity: CausalPolarity::Excitatory,
        mechanism: CausalMechanismKind::Linear,
        lag_steps: 1,
        unless_inhibitors: vec![],
    }];
    let mut initial = BTreeMap::new();
    initial.insert(String::from("containment_action"), 0.0);
    initial.insert(String::from("service_slo_burn_pct"), baseline_slo_burn_pct);

    let branches = vec![
        TwinBranchSpec {
            branch_id: String::from("scoped_containment"),
            action_type_id: action_type.to_string(),
            treatment_node: String::from("containment_action"),
            do_value: containment_intensity,
            outcome_node: String::from("service_slo_burn_pct"),
        },
        TwinBranchSpec {
            branch_id: String::from("baseline_no_action"),
            action_type_id: String::from("noop.observe"),
            treatment_node: String::from("containment_action"),
            do_value: 0.0,
            outcome_node: String::from("service_slo_burn_pct"),
        },
    ];

    let report: TwinSimulationReport = simulate_twin_branches(
        &edges,
        &initial,
        &branches,
        &BTreeMap::new(),
        8,
        0.7,
        0.10,
        0.90,
        true,
    )?;

    let predicted_burn = report
        .branches
        .iter()
        .find(|b| b.branch_id == "scoped_containment")
        .map_or(baseline_slo_burn_pct, |b| b.predicted_outcome.max(0.0));
    let scale = (containment_intensity.ceil().max(1.0)) as u64;
    let predicted_blast_radius = coupled_dependencies.saturating_mul(scale).max(1);

    Ok(ContainmentTwinPreview {
        action_type: action_type.to_string(),
        predicted_slo_burn_pct: predicted_burn,
        predicted_blast_radius,
        comparison_digest: report.comparison_digest,
        execution_authority: false,
    })
}

/// Fail-closed validation of an A3-E standing emergency authorization envelope (Articles 7 & 8).
pub fn validate_a3e_standing_envelope(
    env: &StandingEmergencyEnvelope,
    now_unix_s: u64,
    twin_predicted_blast_radius: u64,
) -> Result<AutonomyClass, &'static str> {
    if env.irreversible {
        return Err("irreversible_requires_a3_h");
    }
    if now_unix_s >= env.valid_until_unix_s {
        return Err("envelope_expired");
    }
    if env.envelope_id.trim().is_empty()
        || env.scope_id.trim().is_empty()
        || env.action_type.trim().is_empty()
        || env.stop_condition.trim().is_empty()
        || env.rollback_plan.trim().is_empty()
        || env.approver_id.trim().is_empty()
        || env.executor_id.trim().is_empty()
        || env.policy_digest.trim().is_empty()
    {
        return Err("missing_safeguard");
    }
    if env.approver_id.trim() == env.executor_id.trim() {
        return Err("approver_equals_executor");
    }
    if !env.precedent_or_drill_verified {
        return Err("missing_precedent_or_drill_evidence");
    }
    if !env.single_operator_prod && env.distinct_approvers < 2 {
        return Err("quorum_insufficient");
    }
    if env.single_operator_prod && env.distinct_approvers < 1 {
        return Err("quorum_insufficient");
    }
    if twin_predicted_blast_radius == 0 || twin_predicted_blast_radius > env.max_blast_radius {
        return Err("blast_radius_exceeded");
    }
    Ok(AutonomyClass::A3E)
}

/// Deterministic FNV-1a 64-bit replay digest for Saga append-only audit chains.
#[must_use]
pub fn compute_security_replay_digest(
    trend_id: &str,
    subscription_id: &str,
    business_service_id: &str,
    decision_verdict: &str,
    evidence_cutoff_unix_s: u64,
) -> String {
    let payload = format!(
        "{}|{}|{}|{}|{}",
        trend_id.trim(),
        subscription_id.trim(),
        business_service_id.trim(),
        decision_verdict.trim(),
        evidence_cutoff_unix_s
    );
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in payload.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_a3e_envelope() -> StandingEmergencyEnvelope {
        StandingEmergencyEnvelope {
            envelope_id: String::from("a3e-env-01"),
            scope_id: String::from("rg-prod-payments"),
            action_type: String::from("remediate.revoke-entra-sessions"),
            stop_condition: String::from("slo_burn_pct > 5.0"),
            rollback_plan: String::from("reissue_verified_session"),
            approver_id: String::from("owner-human-01"),
            executor_id: String::from("thor-workload-sp-01"),
            max_blast_radius: 10,
            valid_until_unix_s: 2_000_000,
            irreversible: false,
            single_operator_prod: false,
            distinct_approvers: 2,
            precedent_or_drill_verified: true,
            policy_digest: String::from("sha256:policy-v1"),
        }
    }

    #[test]
    fn scenario_1_full_loop_twin_and_a3e_authorization() -> Result<(), &'static str> {
        let preview = simulate_security_containment_twin(
            "remediate.revoke-entra-sessions",
            2.0,
            0.5,
            3,
        )?;
        assert!(!preview.execution_authority);
        assert_eq!(preview.predicted_blast_radius, 6);
        let auth = validate_a3e_standing_envelope(
            &valid_a3e_envelope(),
            1_000_000,
            preview.predicted_blast_radius,
        )?;
        assert_eq!(auth, AutonomyClass::A3E);
        Ok(())
    }

    #[test]
    fn scenario_2_epistemic_honesty_blocks_false_healthy() {
        assert_eq!(
            evaluate_epistemic_coverage_state(false, 10, 10, 0, 300),
            EpistemicCoverageState::BlindspotUnknown
        );
        assert_eq!(
            evaluate_epistemic_coverage_state(true, 8, 10, 60, 300),
            EpistemicCoverageState::DegradedStale
        );
        assert_eq!(
            evaluate_epistemic_coverage_state(true, 10, 10, 301, 300),
            EpistemicCoverageState::DegradedStale
        );
        assert_eq!(
            evaluate_epistemic_coverage_state(true, 12, 10, 60, 300),
            EpistemicCoverageState::DegradedStale
        );
        assert_eq!(
            evaluate_epistemic_coverage_state(true, 10, 10, 120, 300),
            EpistemicCoverageState::VerifiedCovered
        );

        let (empty_entries, empty_summary) = project_full_15_trend_matrix("sub-empty", &[]);
        assert_eq!(empty_entries.len(), 15);
        assert_eq!(empty_summary.canonical_trends_present, 15);
        assert_eq!(empty_summary.blindspot_count, 15);
        assert_eq!(empty_summary.verified_count, 0);
        assert!(!empty_summary.all_15_trends_verified);

        let verified_t01 = build_trend_coverage_entry(
            "T01", "sub-01", "svc-auth", true, 10, 10, 15, 300, "entra-graph",
        );
        let degraded_t01 = build_trend_coverage_entry(
            "T01", "sub-01", "svc-auth", true, 8, 10, 15, 300, "entra-graph",
        );
        let (merged_entries, merged_summary) =
            project_full_15_trend_matrix("sub-01", &[verified_t01, degraded_t01]);
        assert_eq!(merged_entries.len(), 15);
        assert_eq!(
            merged_entries[0].coverage_state,
            EpistemicCoverageState::DegradedStale
        );
        assert_eq!(merged_summary.degraded_count, 1);
        assert_eq!(merged_summary.blindspot_count, 14);
        assert_eq!(CANONICAL_SECURITY_ACTION_TYPES.len(), 18);

        let entry = build_trend_coverage_entry(
            "T14",
            "sub-01",
            "",
            false,
            0,
            4,
            0,
            300,
            "syslog-edge",
        );
        assert_eq!(entry.business_service_id, "unknown_service");
        assert_eq!(entry.ownership_layer, ThreatOwnershipLayer::EpistemicEdgeBoundary);
        assert_eq!(entry.coverage_state, EpistemicCoverageState::BlindspotUnknown);

        let summary = summarize_coverage_matrix(&[entry]);
        assert!(!summary.all_15_trends_verified);
        assert!(summary.blindspot_count >= 15);
        assert!(summary.false_healthy_blocked);
    }

    #[test]
    fn scenario_3_odin_objective_precedence_arbitration() {
        assert_eq!(
            arbitrate_objective_precedence(
                ObjectiveRank::SafetySecurityIdentity,
                ObjectiveRank::ServiceSloRtoRpo,
                20,
                false
            ),
            ObjectiveArbitrationOutcome::AllowContainment
        );
        assert_eq!(
            arbitrate_objective_precedence(
                ObjectiveRank::SafetySecurityIdentity,
                ObjectiveRank::ServiceSloRtoRpo,
                65,
                false
            ),
            ObjectiveArbitrationOutcome::AllowWithScopeGuard
        );
        assert_eq!(
            arbitrate_objective_precedence(
                ObjectiveRank::SafetySecurityIdentity,
                ObjectiveRank::SafetySecurityIdentity,
                30,
                false
            ),
            ObjectiveArbitrationOutcome::NarrowScopeAndHil
        );
        assert_eq!(
            arbitrate_objective_precedence(
                ObjectiveRank::SafetySecurityIdentity,
                ObjectiveRank::CostOptimization,
                5,
                true
            ),
            ObjectiveArbitrationOutcome::DenyHardViolation
        );
    }

    #[test]
    fn scenario_4_and_5_a3e_denies_irreversible_self_exec_expiry_and_blast_overflow() {
        let mut irrev = valid_a3e_envelope();
        irrev.irreversible = true;
        assert_eq!(
            validate_a3e_standing_envelope(&irrev, 1_000_000, 2),
            Err("irreversible_requires_a3_h")
        );

        let mut same_actor = valid_a3e_envelope();
        same_actor.executor_id = same_actor.approver_id.clone();
        assert_eq!(
            validate_a3e_standing_envelope(&same_actor, 1_000_000, 2),
            Err("approver_equals_executor")
        );

        let env = valid_a3e_envelope();
        assert_eq!(
            validate_a3e_standing_envelope(&env, 2_000_000, 2),
            Err("envelope_expired")
        );
        assert_eq!(
            validate_a3e_standing_envelope(&env, 1_000_000, 11),
            Err("blast_radius_exceeded")
        );
    }

    #[test]
    fn scenario_6_deterministic_replay_and_all_15_trends_registered() {
        assert_eq!(CANONICAL_THREAT_TRENDS.len(), 15);
        assert_eq!(
            classify_trend_ownership_layer("T01"),
            ThreatOwnershipLayer::NativeControlPlane
        );
        assert_eq!(
            classify_trend_ownership_layer("T10"),
            ThreatOwnershipLayer::GovernedOrchestration
        );
        assert_eq!(
            classify_trend_ownership_layer("T14"),
            ThreatOwnershipLayer::EpistemicEdgeBoundary
        );
        let d1 = compute_security_replay_digest("T01", "sub-1", "svc-pay", "a3_e", 1_700_000);
        let d2 = compute_security_replay_digest("T01", "sub-1", "svc-pay", "a3_e", 1_700_000);
        let d3 = compute_security_replay_digest("T01", "sub-1", "svc-pay", "a3_h", 1_700_000);
        assert_eq!(d1, d2);
        assert_ne!(d1, d3);
    }
}
