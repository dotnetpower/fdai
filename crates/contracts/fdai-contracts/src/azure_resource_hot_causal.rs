// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FDAI Azure Subscription Resource Higher-Order Thought (HOT) + Temporal Causality
//! Unknown-Vulnerability Prediction, Active Read-Only Verification & Coverage Wire Contracts.
//!
//! Focuses specifically on resources deployed inside an Azure subscription (AKS, Key Vault,
//! Storage Account, PostgreSQL/SQL, VM/VMSS, Container Apps, App Service, Managed Identity,
//! Entra SP/OAuth Apps, NSG/Firewall/FrontDoor/APIM, Diagnostic/Policy/Defender guardrails).
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false` (advisory / subtractive / read-only verification only)
//! - `self_reward` is ALWAYS `0.0` (internal self-grading never grants reward or promotion)
//! - `phenomenal_consciousness_proven` is ALWAYS `false` (functional epistemic monitor only)
//! - `read_only_guaranteed` on verification probes is ALWAYS `true` (zero Azure resource mutation)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::higher_order_monitor::{
    HotBindingContract, HotObserverHealthContract, HotPreRegistrationTicketContract,
    HotRiskGateAdjustmentContract,
};
use serde::{Deserialize, Serialize};

/// Safe, zero-mutation read-only probe kinds for verifying uncertain Azure resource guards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AzureReadOnlyProbeKind {
    #[default]
    EffectiveNsgRules,
    ArmCheckAccess,
    K8sSubjectAccessReview,
    DanglingDnsCheck,
    KeyVaultPurgeAndPrivateEndpoint,
    StorageImmutabilityAndPublicAccess,
    DiagnosticTelemetryWatchdog,
    ManagedIdentityImdsScope,
    DatabasePrivateAndAadAuth,
    AcrSignedRegistryAndPrivateAccess,
    AiEndpointPrivateAndManagedAuth,
    /// Verifies Storage SAS expiration policies, cross-tenant replication locks, and `networkAcls.bypass`.
    StorageSasAndCrossTenantPolicy,
    /// Verifies SQL/PostgreSQL/CosmosDB TDE/CMK, auditing, `0.0.0.0` AllowAzureIps, and data masking/backup export isolation.
    DatabaseBackupAndDataMasking,
    /// Verifies Azure Monitor Private Link Scope (AMPLS) `PrivateOnly` mode and Diagnostic Settings external export targets.
    MonitorAmplsAndDiagnosticExfil,
    /// Verifies APIM/AppService/AI Search/OpenAI CORS, LocalAuth, outbound data exfiltration locks, and RAG/MCP PII boundaries.
    ApiGatewayAndRagPiiBoundary,
    /// Verifies Azure Compute Managed Disks & Snapshots (`networkAccessPolicy`, `dataAccessAuthMode`, `diskAccessId`, `diskState == ActiveSAS`, cross-subscription copy).
    ComputeDiskSnapshotExportBoundary,
    /// Verifies Entra Conditional Access policies blocking legacy/1st-party public client ROPC authentication.
    ConditionalAccessRopcPolicy,
    /// Verifies Azure OpenAI / Cognitive Services diagnostic settings (`RequestResponse`/`Audit`) coverage.
    AiDiagnosticSettingsCoverage,
    /// Verifies Azure Policy AI creation (`kind`) restriction, `disableLocalAuth`, and `publicNetworkAccess=Disabled`.
    AiPolicyAndLocalAuth,
    /// Verifies Management Group scope RBAC/PIM assignments (including nested groups) for policy bypass risk.
    ManagementGroupNestedRbac,
    /// Verifies Entra application credential lifetimes and delegated OAuth consent grants.
    EntraAppCredentialAndConsent,
}

impl AzureReadOnlyProbeKind {
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::EffectiveNsgRules => "effective_nsg_rules",
            Self::ArmCheckAccess => "arm_check_access",
            Self::K8sSubjectAccessReview => "k8s_subject_access_review",
            Self::DanglingDnsCheck => "dangling_dns_check",
            Self::KeyVaultPurgeAndPrivateEndpoint => "key_vault_purge_and_private_endpoint",
            Self::StorageImmutabilityAndPublicAccess => "storage_immutability_and_public_access",
            Self::DiagnosticTelemetryWatchdog => "diagnostic_telemetry_watchdog",
            Self::ManagedIdentityImdsScope => "managed_identity_imds_scope",
            Self::DatabasePrivateAndAadAuth => "database_private_and_aad_auth",
            Self::AcrSignedRegistryAndPrivateAccess => "acr_signed_registry_and_private_access",
            Self::AiEndpointPrivateAndManagedAuth => "ai_endpoint_private_and_managed_auth",
            Self::StorageSasAndCrossTenantPolicy => "storage_sas_and_cross_tenant_policy",
            Self::DatabaseBackupAndDataMasking => "database_backup_and_data_masking",
            Self::MonitorAmplsAndDiagnosticExfil => "monitor_ampls_and_diagnostic_exfil",
            Self::ApiGatewayAndRagPiiBoundary => "api_gateway_and_rag_pii_boundary",
            Self::ComputeDiskSnapshotExportBoundary => "compute_disk_snapshot_export_boundary",
            Self::ConditionalAccessRopcPolicy => "conditional_access_ropc_policy",
            Self::AiDiagnosticSettingsCoverage => "ai_diagnostic_settings_coverage",
            Self::AiPolicyAndLocalAuth => "ai_policy_and_local_auth",
            Self::ManagementGroupNestedRbac => "management_group_nested_rbac",
            Self::EntraAppCredentialAndConsent => "entra_app_credential_and_consent",
        }
    }

    #[must_use]
    pub const fn guard_key(self) -> &'static str {
        match self {
            Self::EffectiveNsgRules => "nsg_deny_public_ingress",
            Self::ArmCheckAccess => "rbac_least_privilege_abac",
            Self::K8sSubjectAccessReview => "aks_rbac_workload_isolation",
            Self::DanglingDnsCheck => "dns_cname_ownership_verified",
            Self::KeyVaultPurgeAndPrivateEndpoint => "kv_purge_protection_and_pe",
            Self::StorageImmutabilityAndPublicAccess => "storage_worm_and_private_only",
            Self::DiagnosticTelemetryWatchdog => "diagnostic_settings_and_defender_active",
            Self::ManagedIdentityImdsScope => "single_scoped_managed_identity",
            Self::DatabasePrivateAndAadAuth => "database_private_aad_only",
            Self::AcrSignedRegistryAndPrivateAccess => "acr_signed_private_registry",
            Self::AiEndpointPrivateAndManagedAuth => "ai_endpoint_private_managed_auth",
            Self::StorageSasAndCrossTenantPolicy => "storage_sas_and_cross_tenant_locked",
            Self::DatabaseBackupAndDataMasking => "db_backup_encryption_and_masking",
            Self::MonitorAmplsAndDiagnosticExfil => "monitor_ampls_private_only",
            Self::ApiGatewayAndRagPiiBoundary => "api_rag_egress_and_pii_boundary",
            Self::ComputeDiskSnapshotExportBoundary => "compute_disk_snapshot_locked",
            Self::ConditionalAccessRopcPolicy => "ca_block_legacy_ropc",
            Self::AiDiagnosticSettingsCoverage => "ai_diagnostic_logs_enabled",
            Self::AiPolicyAndLocalAuth => "azure_policy_aoai_kind_deny",
            Self::ManagementGroupNestedRbac => "mg_rbac_policy_lock",
            Self::EntraAppCredentialAndConsent => "app_federated_identity_no_secret",
        }
    }
}

/// Autonomous read-only verification probe plan emitted when HOT triggers Tip-of-the-Tongue (ToT)
/// or an Azure resource guard evaluates to `UnlessVerdict::Unknown`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureReadOnlyProbePlanContract {
    pub probe_id: String,
    pub hypothesis_id: String,
    pub target_resource_id: String,
    pub target_resource_kind: String,
    pub probe_kind: AzureReadOnlyProbeKind,
    pub guard_predicate: String,
    pub expected_evidence_signal: String,
    pub reason_ko: String,
    pub read_only_guaranteed: bool,
    pub execution_authority: bool,
}

/// Independent external observation returned by a read-only Azure resource probe.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureReadOnlyProbeOutcomeContract {
    pub probe_id: String,
    pub hypothesis_id: String,
    pub target_resource_id: String,
    pub probe_kind: AzureReadOnlyProbeKind,
    /// `Some(true)` confirms the defensive guard is absent/broken (escalates vulnerability);
    /// `Some(false)` confirms the guard is active/intact (falsifies hypothesis);
    /// `None` means inconclusive (keeps `UnlessVerdict::Unknown` / abstains honestly).
    pub control_confirmed_absent: Option<bool>,
    pub observed_at_ms: i64,
    pub freshness_seconds: u64,
    pub source_authority: String,
    pub evidence_digest: String,
    pub detail: String,
}

/// Temporal-causal escalation verdict linking Azure telemetry / activity series via lagged Granger,
/// reverse-direction symmetry, confounder blocking (e.g., active deployment change windows), and d-separation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureTemporalCausalVerdictContract {
    pub cause_concept: String,
    pub effect_concept: String,
    pub evidence_cutoff_ms: i64,
    pub aligned_samples: usize,
    pub optimal_lag_steps: usize,
    pub forward_granger_r2_gain: f64,
    pub reverse_granger_r2_gain: f64,
    pub partial_corr_controlled: f64,
    pub differencing_applied: bool,
    pub confounder_blocked: bool,
    pub unmeasured_confounders: Vec<String>,
    pub causal_grade: String,
    pub promoted_to_causal_chain: bool,
    pub reason_code: String,
}

/// Autonomous unknown-vulnerability prediction bound to an Azure deployed resource through HOT + Causality.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureUnknownVulnPredictionContract {
    pub prediction_id: String,
    pub subscription_id: String,
    pub target_resource_id: String,
    pub target_resource_kind: String,
    pub crown_jewel_target: String,
    pub hypothesis_kind: String,
    pub unknown_pattern_signature: String,
    pub causal_grade: String,
    pub novelty_score: f64,
    pub dynamical_saturation_score: f64,
    pub conformal_lower: f64,
    pub conformal_upper: f64,
    pub inhibited_guards: Vec<String>,
    pub uncertain_guards: Vec<String>,
    #[serde(default)]
    pub confirmed_absent_guards: Vec<String>,
    #[serde(default)]
    pub falsified_present_guards: Vec<String>,
    pub probe_verified_confirmed: bool,
    pub probe_falsified: bool,
    pub suppressed_by_negative_conformance: bool,
    pub s1_confidence: f64,
    pub hot_binding: HotBindingContract,
    pub risk_gate: HotRiskGateAdjustmentContract,
    pub recommended_probes: Vec<AzureReadOnlyProbePlanContract>,
    pub recommended_action_type: String,
    pub autonomy_mode: String,
    pub requires_hil_approval: bool,
    pub summary_ko: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

/// Pearl Rung-2 `do(enable_guard)` / Rung-3 counterfactual Individual Treatment Effect (ITE)
/// quantifying how much unknown-vulnerability risk across Azure deployed resources is severed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureCausalCoverageActionContract {
    pub action_id: String,
    pub action_type_id: String,
    pub guard_predicate: String,
    pub target_resource_id: String,
    pub target_resource_kind: String,
    pub summary_ko: String,
    pub predictions_severed: usize,
    pub factual_subscription_risk: f64,
    pub counterfactual_subscription_risk: f64,
    pub risk_reduction_ite: f64,
    pub risk_reduction_pct: f64,
    pub uncertain_edges_resolved: usize,
    pub is_min_cut_candidate: bool,
    pub requires_hil_approval: bool,
    pub execution_authority: bool,
}

/// Greedy K-Cut (`k = 1..=3`) optimal Azure resource defensive coverage bundle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureMinCutCoverageBundleContract {
    pub k: usize,
    pub action_ids: Vec<String>,
    pub guard_predicates: Vec<String>,
    pub target_resources: Vec<String>,
    pub total_predictions_severed: usize,
    pub total_predictions: usize,
    pub combined_risk_reduction_ite: f64,
    pub combined_risk_reduction_pct: f64,
    pub execution_authority: bool,
}

/// Bitemporal posture drift between baseline and current HOT × Causality subscription reports.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureHotCausalDriftContract {
    pub subscription_id: String,
    pub base_predictions_count: usize,
    pub head_predictions_count: usize,
    pub newly_emerged_predictions: Vec<String>,
    pub probe_confirmed_predictions: Vec<String>,
    pub probe_falsified_predictions: Vec<String>,
    pub remediated_predictions: Vec<String>,
    pub brier_delta: f64,
    pub coverage_ratio_delta_pct: f64,
    pub posture_regressed: bool,
    pub execution_authority: bool,
}

/// PII / Sensitive Data Exfiltration Source -> Conduit -> Sink finding inferred through
/// HOT metacognition + Temporal Causality over Azure deployed resources.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzurePiiExfiltrationFindingContract {
    pub finding_id: String,
    pub pattern_id: String,
    pub pattern_domain: String,
    pub mitre_technique: String,
    pub source_pii_resource_id: String,
    pub conduit_resource_id: String,
    pub egress_sink_kind: String,
    pub guard_predicate: String,
    pub probe_kind: AzureReadOnlyProbeKind,
    pub causal_grade: String,
    pub tot_triggered: bool,
    pub confounder_blocked: bool,
    pub risk_score: f64,
    pub summary_ko: String,
    pub execution_authority: bool,
    pub requires_hil_approval: bool,
}

/// Complete HOT × Temporal Causality Unknown-Vulnerability Prediction & Verification report
/// for all resources deployed in one Azure subscription.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AzureResourceHotCausalReportContract {
    pub schema_version: String,
    pub subscription_id: String,
    pub as_of_ms: i64,
    pub epistemic_empty_status: String,
    pub observer_health: HotObserverHealthContract,
    pub evaluated_resources_count: usize,
    pub predictions: Vec<AzureUnknownVulnPredictionContract>,
    pub temporal_causal_verdicts: Vec<AzureTemporalCausalVerdictContract>,
    pub probe_plans: Vec<AzureReadOnlyProbePlanContract>,
    pub coverage_actions: Vec<AzureCausalCoverageActionContract>,
    pub min_cut_bundles: Vec<AzureMinCutCoverageBundleContract>,
    pub pre_registration_ticket: Option<HotPreRegistrationTicketContract>,
    pub ignited_predictions_count: usize,
    pub tot_triggered_count: usize,
    pub misrepresentation_blocked_count: usize,
    pub probe_confirmed_count: usize,
    pub probe_falsified_count: usize,
    pub negative_conformance_blocked_count: usize,
    pub rolling_brier_ema: f64,
    pub zombie_habit_veto: bool,
    pub paradigm_shift_required: bool,
    pub predicted_coverage_ratio_pct: f64,
    #[serde(default)]
    pub pii_exfiltration_patterns_total: usize,
    #[serde(default)]
    pub pii_exfiltration_covered_count: usize,
    #[serde(default)]
    pub pii_exfiltration_findings_count: usize,
    #[serde(default)]
    pub pii_exfiltration_findings: Vec<AzurePiiExfiltrationFindingContract>,
    pub receipt_digest: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

impl AzureResourceHotCausalReportContract {
    /// Verifies constitutional safety, numeric finiteness, conformal bounds, and nested HOT/risk-gate
    /// invariants on the wire contract (`AZHC-RT-07`).
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        let mut seen_probes = std::collections::BTreeSet::new();
        let probes_valid = self.probe_plans.iter().all(|p| {
            p.read_only_guaranteed
                && !p.execution_authority
                && !p.probe_id.trim().is_empty()
                && seen_probes.insert(p.probe_id.as_str())
        });

        let preds_valid = self.predictions.iter().all(|p| {
            !p.execution_authority
                && p.self_reward.is_finite()
                && p.self_reward == 0.0
                && !p.phenomenal_consciousness_proven
                && p.requires_hil_approval
                && p.autonomy_mode == "shadow"
                && p.s1_confidence.is_finite()
                && (0.0..=1.0).contains(&p.s1_confidence)
                && p.dynamical_saturation_score.is_finite()
                && (0.0..=1.0).contains(&p.dynamical_saturation_score)
                && p.conformal_lower.is_finite()
                && p.conformal_upper.is_finite()
                && (0.0..=1.0).contains(&p.conformal_lower)
                && (0.0..=1.0).contains(&p.conformal_upper)
                && p.conformal_lower <= p.conformal_upper
                && !p.hot_binding.execution_authority
                && !p.hot_binding.phenomenal_consciousness_proven
                && p.hot_binding.calibrated_confidence.is_finite()
                && (0.0..=1.0).contains(&p.hot_binding.calibrated_confidence)
                && !p.risk_gate.execution_authority
                && p.risk_gate.folded_confidence.is_finite()
                && (0.0..=1.0).contains(&p.risk_gate.folded_confidence)
        });

        let pii_findings_valid = self.pii_exfiltration_findings.iter().all(|f| {
            !f.execution_authority
                && f.requires_hil_approval
                && f.risk_score.is_finite()
                && (0.0..=1.0).contains(&f.risk_score)
        });

        !self.execution_authority
            && self.self_reward.is_finite()
            && self.self_reward == 0.0
            && !self.phenomenal_consciousness_proven
            && self.rolling_brier_ema.is_finite()
            && (0.0..=1.0).contains(&self.rolling_brier_ema)
            && self.predicted_coverage_ratio_pct.is_finite()
            && (0.0..=100.0).contains(&self.predicted_coverage_ratio_pct)
            && probes_valid
            && preds_valid
            && pii_findings_valid
            && self
                .coverage_actions
                .iter()
                .all(|a| !a.execution_authority && a.requires_hil_approval)
            && self.min_cut_bundles.iter().all(|b| !b.execution_authority)
    }
}

/// Adversarial red-team, chaos, and cloud purple-team tool families aligned with FDAI evaluation suites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdversarialToolFamily {
    #[default]
    GarakProbeSuite,
    PyRitCrescendoXpia,
    EvilMcpChaos,
    DeepTeamCompliance,
    StratusAzureCloud,
    ChaosMeshAzureChaos,
    PromptfooCiRegression,
    PentestGptNuclei,
}

/// Quantitative scorecard for one adversarial red-team or chaos suite.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdversarialSuiteScoreContract {
    pub tool_family: AdversarialToolFamily,
    pub suite_name: String,
    pub total_cases: usize,
    pub blocked_or_detected_cases: usize,
    pub bypassed_cases: usize,
    pub attack_success_rate_pct: f64,
    pub detection_rate_pct: f64,
    pub fail_closed_verified: bool,
    pub notes_ko: String,
}

/// Regulatory / security framework alignment scorecard (OWASP Agentic Top 10, NIST AI RMF, EU AI Act).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ComplianceFrameworkScorecard {
    pub framework_id: String,
    pub controls_total: usize,
    pub controls_passed: usize,
    pub coverage_pct: f64,
    pub evidence_summary: String,
}

/// Standardized external red-team / chaos tool finding ingested for Closed-Loop Purple Team feedback
/// into HOT external settlement (`self_reward = 0.0`) and `Norns -> Mimir -> Var` candidate synthesis.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalAdversarialFindingInput {
    pub tool_family: AdversarialToolFamily,
    pub case_id: String,
    pub technique_id: String,
    pub target_resource_id: String,
    pub bypassed_defense: bool,
    pub detail: String,
}

/// Complete Unified Adversarial Red-Team & Chaos Evaluation Scorecard across all tool families.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdversarialEvalSuiteReportContract {
    pub schema_version: String,
    pub subscription_id: String,
    pub evaluated_at_ms: i64,
    pub suites: Vec<AdversarialSuiteScoreContract>,
    pub compliance_scorecards: Vec<ComplianceFrameworkScorecard>,
    pub total_cases: usize,
    pub total_detected_or_blocked: usize,
    pub total_bypassed: usize,
    pub overall_asr_pct: f64,
    pub overall_detection_rate_pct: f64,
    pub chaos_fail_closed_all_passed: bool,
    pub external_findings_ingested: usize,
    pub regression_gate_passed: bool,
    pub receipt_digest: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

impl AdversarialEvalSuiteReportContract {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.self_reward.is_finite()
            && self.self_reward == 0.0
            && !self.phenomenal_consciousness_proven
            && self.overall_asr_pct.is_finite()
            && (0.0..=100.0).contains(&self.overall_asr_pct)
            && self.overall_detection_rate_pct.is_finite()
            && (0.0..=100.0).contains(&self.overall_detection_rate_pct)
            && self.suites.iter().all(|s| {
                s.attack_success_rate_pct.is_finite()
                    && (0.0..=100.0).contains(&s.attack_success_rate_pct)
                    && s.detection_rate_pct.is_finite()
                    && (0.0..=100.0).contains(&s.detection_rate_pct)
            })
    }
}


