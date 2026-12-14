//! Zero-I/O Azure Subscription Deployed Resource HOT (Higher-Order Thought) × Temporal Causality
//! Autonomous Unknown-Vulnerability Prediction, Active Read-Only Verification & Coverage Engine.
//!
//! Bridges FDAI's four core epistemic & causal pillars specifically for resources deployed inside
//! an Azure subscription (AKS, Key Vault, Storage Account, PostgreSQL/SQL, VM/VMSS, Container Apps,
//! Managed Identity, Entra SP, NSG/Firewall, AppGW/APIM, Diagnostic/Policy/Defender guardrails):
//! 1. **HOT Metacognition (`crate::higher_order_monitor` + `crate::anti_hallucination`)**:
//!    - Observer coverage & freshness health (`evaluate_observer_hot_health` + `resolve_epistemic_empty`)
//!      so telemetry blindspots are classified as `incomplete_unverified_empty`, never fake-safe `verified_empty`.
//!    - Pre-reasoning Feeling-of-Knowing (FoK) & Tip-of-the-Tongue (ToT) sweep expansion.
//!    - S1 -> H2 binding, misrepresentation blocking, subtractive-only risk gate & rubric folding.
//!    - Two-Phase pre-registration tickets, external-only settlement (`self_reward == 0.0`),
//!      rolling Brier EMA, Zombie-Habit Veto, and Negative Conformance Ledger.
//! 2. **Temporal Causality (`crate::temporal_causal`)**:
//!    - Strict `as_of` cutoff lagged Granger causality + reverse-direction symmetry check +
//!      deployment/change-window confounder blocking + Pearl d-separation classification on
//!      Azure resource security time series (separating genuine zero-day causal chains from
//!      confounded/spurious correlation).
//! 3. **Dynamical Causal Feedback & Conformal Bounds (`crate::causal_ontology`)**:
//!    - Time-unrolled nonlinear lateral-movement / privilege-escalation simulation
//!      (`simulate_time_unrolled_feedback`) with 3-valued `unless` guard states (`Allow`/`Inhibit`/`Unknown`)
//!      and Conformal prediction intervals.
//! 4. **Autonomous Read-Only Verification & Pearl Rung-2/3 Min-Cut Coverage**:
//!    - Auto-emits zero-mutation Azure read-only probe plans (`EffectiveNsgRules`, `ArmCheckAccess`,
//!      `K8sSubjectAccessReview`, `DanglingDnsCheck`, `KeyVaultPurgeAndPrivateEndpoint`,
//!      `StorageImmutabilityAndPublicAccess`, `DiagnosticTelemetryWatchdog`, `ManagedIdentityImdsScope`)
//!      whenever HOT triggers ToT or a guard is `Unknown`.
//!    - Reconciles independent external probe outcomes via `adjudicate_cross_authority`, upgrading
//!      confirmed gaps to `interventional_verified` or falsifying false alarms.
//!    - Computes Pearl Rung-2 `do(enable_guard)` counterfactual ITE and Greedy K-Cut (`k = 1..=3`)
//!      minimum-cut defensive coverage bundles across all deployed Azure resources.
//!
//! Constitutional invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0`.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::anti_hallucination::{evaluate_subtractive_rubric_with_hot, resolve_epistemic_empty};
use crate::causal_ontology::{
    evaluate_unless_inhibition, simulate_time_unrolled_feedback, CausalEdge, CausalGraph,
    UnlessVerdict,
};
use crate::higher_order_monitor::{
    apply_hot_subtractive_risk_gate, bind_higher_order_thought, clamp01_finite,
    compute_hot_canonical_digest_hex, compute_recurrent_convergence, evaluate_observer_hot_health,
    evaluate_pre_reasoning_meta, round4, ExternalSettlementMeasurement, HotDomainCalibrationState,
    HotPostSettlementContract, HotPreRegistrationTicketContract, NegativeConformanceLedger,
    DEFAULT_IGNITION_THRESHOLD, DEFAULT_PARADIGM_SHIFT_DRIFT, DEFAULT_TICKET_TTL_MS,
};
use crate::temporal_causal::{
    infer_temporal_causal_verdict, promote_causal_evidence_grade, CausalEvidenceGrade,
    InterventionEvidenceInput, MetricTimeSeries,
};
use crate::unknown_vuln_discovery::{evaluate_security_invariants, SecurityInvariantDsl};
use crate::GateVerdict;
use fdai_contracts::azure_resource_hot_causal::{
    AzureHotCausalDriftContract, AzureReadOnlyProbeKind, AzureReadOnlyProbeOutcomeContract,
    AzureReadOnlyProbePlanContract, AzureResourceHotCausalReportContract,
    AzureTemporalCausalVerdictContract, AzureUnknownVulnPredictionContract,
};
use fdai_contracts::subscription_security::{
    SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

pub const AZURE_HOT_CAUSAL_SCHEMA_VERSION: &str = "1.0.0";
pub const AZURE_HOT_CAUSAL_DOMAIN_SLUG: &str = "azure-subscription-unknown-vuln";
pub const MAX_PREDICTIONS_PER_SUBSCRIPTION: usize = 128;
pub const MAX_PROBE_PLANS_PER_SUBSCRIPTION: usize = 128;
pub const MAX_SECURITY_SERIES_PAIRS: usize = 24;
pub const DEFAULT_CONFORMAL_HALF_WIDTH: f64 = 0.12;
pub const MAX_PROBE_FRESHNESS_SECONDS: u64 = 900;
pub const MAX_PROBE_AGE_MS: i64 = 3_600_000;


pub mod adversarial_eval_harness;
pub mod adversarial_prompt_decoders;
pub mod adversarial_prompt_mcp_guard;
mod counterfactual;
pub mod disk_snapshot_exfil;
pub mod pii_exfiltration;
pub mod research_proof_suite;
mod probes;
#[cfg(test)]
mod tests;

pub use adversarial_eval_harness::run_adversarial_tool_suite_matrix;
pub use research_proof_suite::{
    evaluate_research_proof_adversarial_suite, run_adversarial_tool_suite_matrix_with_research_proofs,
    ResearchProofAdversarialReceipt,
};
pub use adversarial_prompt_mcp_guard::{
    evaluate_mcp_tool_audit_core, evaluate_multi_turn_crescendo_core, evaluate_prompt_taint_core,
    is_obfuscated_private_or_metadata_ip, normalize_adversarial_text_core,
    scan_payload_for_pii_and_secrets, CoreMcpToolAuditVerdict, CoreMultiTurnCrescendoVerdict,
    CorePromptTaintVerdict, CoreTrustOrigin,
};
pub use counterfactual::compute_azure_counterfactual_coverage_plan;
pub use disk_snapshot_exfil::{
    evaluate_disk_snapshot_causal_exfil_chains, is_trusted_azure_backup_actor,
};
pub use pii_exfiltration::{
    evaluate_pii_exfiltration_hot_causal, is_pii_sensitive_node, PiiExfiltrationPatternSpec,
    PII_EXFIL_PATTERN_CATALOG,
};
pub use probes::{
    adjudicate_read_only_probe_outcomes, is_trusted_azure_probe_authority,
    is_valid_sha256_probe_digest,
};
use counterfactual::{build_dynamical_security_edges, conformal_half_width};
use probes::{
    action_type_for_guard, is_constitutional_floor_node, probe_kind_for_guard,
    sanitize_and_dedup_snapshot_nodes, synthesize_tri_state_guard_map,
};

/// One directed telemetry hypothesis pair evaluated by `temporal_causal::infer_temporal_causal_verdict`
/// (e.g., `rbac_write_rate -> keyvault_get_secret_rate` controlled for `deployment_change_rate`).
#[derive(Clone, Debug, PartialEq)]
pub struct AzureSecurityCausalPairInput {
    pub cause_series: MetricTimeSeries,
    pub effect_series: MetricTimeSeries,
    pub confounders: Vec<MetricTimeSeries>,
    pub target_resource_id: Option<String>,
    pub max_skew_ms: i64,
    pub max_lag: usize,
}

/// Complete input bundle for one HOT × Causality Azure subscription unknown-vulnerability evaluation.
#[derive(Clone, Debug)]
pub struct AzureResourceHotCausalInput {
    pub snapshot: SubscriptionSecuritySnapshot,
    /// Optional tri-state map of Azure guard predicate -> `Some(true)` active / `Some(false)` absent / `None` unknown.
    pub guard_states: BTreeMap<String, Option<bool>>,
    /// High-resolution Hot/Warm telemetry pairs for temporal-causal Granger/confounder verification.
    pub telemetry_pairs: Vec<AzureSecurityCausalPairInput>,
    /// Independent read-only probe results gathered from Azure control/data plane.
    pub probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    /// Observer liveness metrics for `evaluate_observer_hot_health`.
    pub observer_elapsed_seconds: f64,
    pub observer_covered_seconds: f64,
    pub observer_poll_interval_seconds: f64,
    pub observer_has_error: bool,
    pub observer_lineage_valid: bool,
    /// Historical absolute residuals from prior settled forecasts for Conformal bounds.
    pub historical_residuals: Vec<f64>,
    /// Optional ticket ID to pre-register in `HotDomainCalibrationState`.
    pub pre_register_ticket_id: Option<u64>,
    pub now_unix_ms: u64,
}

impl AzureResourceHotCausalInput {
    #[must_use]
    pub fn from_snapshot(snapshot: SubscriptionSecuritySnapshot, now_unix_ms: u64) -> Self {
        Self {
            snapshot,
            guard_states: BTreeMap::new(),
            telemetry_pairs: Vec::new(),
            probe_outcomes: Vec::new(),
            observer_elapsed_seconds: 3600.0,
            observer_covered_seconds: 3600.0,
            observer_poll_interval_seconds: 60.0,
            observer_has_error: false,
            observer_lineage_valid: true,
            historical_residuals: Vec::new(),
            pre_register_ticket_id: None,
            now_unix_ms,
        }
    }
}


pub(crate) fn node_kind_slug(kind: SecurityNodeKind) -> &'static str {
    match kind {
        SecurityNodeKind::Internet => "internet",
        SecurityNodeKind::PublicEndpoint => "public_endpoint",
        SecurityNodeKind::ComputeWorkload => "compute_workload",
        SecurityNodeKind::ContainerCluster => "container_cluster",
        SecurityNodeKind::ManagedIdentity => "managed_identity",
        SecurityNodeKind::HumanPrincipal => "human_principal",
        SecurityNodeKind::RoleAssignment => "role_assignment",
        SecurityNodeKind::KeyVault => "key_vault",
        SecurityNodeKind::Database => "database",
        SecurityNodeKind::StorageAccount => "storage_account",
        SecurityNodeKind::ContainerRegistry => "container_registry",
        SecurityNodeKind::AiEndpoint => "ai_endpoint",
        SecurityNodeKind::NetworkSecurityGroup => "network_security_group",
        SecurityNodeKind::SubscriptionControlPlane => "subscription_control_plane",
        SecurityNodeKind::RunnerHost => "runner_host",
        SecurityNodeKind::ManagedDisk => "managed_disk",
        SecurityNodeKind::DiskSnapshot => "disk_snapshot",
        SecurityNodeKind::EntraApplication => "entra_application",
        SecurityNodeKind::ServicePrincipal => "service_principal",
        SecurityNodeKind::EphemeralCredential => "ephemeral_credential",
        SecurityNodeKind::OAuthConsentGrant => "oauth_consent_grant",
        SecurityNodeKind::ConditionalAccessPolicy => "conditional_access_policy",
        SecurityNodeKind::ManagementGroup => "management_group",
        SecurityNodeKind::PolicyAssignment => "policy_assignment",
        SecurityNodeKind::AiModelDeployment => "ai_model_deployment",
        SecurityNodeKind::SessionFingerprint => "session_fingerprint",
    }
}

fn causal_grade_slug(grade: CausalEvidenceGrade) -> &'static str {
    match grade {
        CausalEvidenceGrade::InsufficientEvidence => "insufficient_evidence",
        CausalEvidenceGrade::AssociationOnly => "association_only",
        CausalEvidenceGrade::Confounded => "confounded",
        CausalEvidenceGrade::TemporalGrangerSupported => "temporal_granger_supported",
        CausalEvidenceGrade::QuasiExperimental => "quasi_experimental",
        CausalEvidenceGrade::InterventionalVerified => "interventional_verified",
    }
}

fn causal_grade_score(grade: CausalEvidenceGrade) -> f64 {
    match grade {
        CausalEvidenceGrade::InsufficientEvidence => 0.20,
        CausalEvidenceGrade::AssociationOnly => 0.35,
        CausalEvidenceGrade::Confounded => 0.18,
        CausalEvidenceGrade::TemporalGrangerSupported => 0.72,
        CausalEvidenceGrade::QuasiExperimental => 0.85,
        CausalEvidenceGrade::InterventionalVerified => 0.96,
    }
}

fn build_azure_security_causal_graph() -> CausalGraph {
    let mut g = CausalGraph::default();
    // Standard Azure attack-chain temporal causality graph (confounded by deployment_change_rate)
    g.add_edge("deployment_change_rate", "rbac_write_rate", 0.45, &[]);
    g.add_edge("deployment_change_rate", "keyvault_get_secret_rate", 0.35, &[]);
    g.add_edge("deployment_change_rate", "nsg_allow_drift", 0.40, &[]);
    g.add_edge("deployment_change_rate", "storage_egress_mb", 0.30, &[]);
    g.add_edge(
        "nsg_allow_drift",
        "aks_api_probe_rate",
        0.75,
        &["nsg_deny_public_ingress"],
    );
    g.add_edge(
        "aks_api_probe_rate",
        "mi_token_request_rate",
        0.78,
        &["aks_rbac_workload_isolation"],
    );
    g.add_edge(
        "mi_token_request_rate",
        "rbac_write_rate",
        0.82,
        &["single_scoped_managed_identity"],
    );
    g.add_edge(
        "rbac_write_rate",
        "keyvault_get_secret_rate",
        0.86,
        &["rbac_least_privilege_abac", "kv_purge_protection_and_pe"],
    );
    g.add_edge(
        "entra_token_replay_rate",
        "rbac_write_rate",
        0.88,
        &["rbac_least_privilege_abac"],
    );
    g.add_edge(
        "keyvault_get_secret_rate",
        "storage_egress_mb",
        0.84,
        &["storage_worm_and_private_only"],
    );
    g.add_edge(
        "diagnostic_silence_gap",
        "storage_egress_mb",
        0.70,
        &["diagnostic_settings_and_defender_active"],
    );
    // Extended Azure deployed resource causal paths (`AZHC-RT-21`): ACR, AI Foundry/OpenAI, PostgreSQL/SQL
    g.add_edge(
        "acr_untrusted_push_rate",
        "aks_api_probe_rate",
        0.80,
        &["acr_signed_private_registry", "aks_rbac_workload_isolation"],
    );
    g.add_edge(
        "ai_prompt_taint_rate",
        "keyvault_get_secret_rate",
        0.84,
        &["ai_endpoint_private_managed_auth", "kv_purge_protection_and_pe"],
    );
    g.add_edge(
        "db_public_bruteforce_rate",
        "storage_egress_mb",
        0.78,
        &["database_private_aad_only", "storage_worm_and_private_only"],
    );
    g
}


/// Evaluates an Azure subscription's deployed resources through FDAI's unified
/// **HOT (Higher-Order Thought) × Temporal & Dynamical Causality** unknown-vulnerability
/// prediction, read-only probe planning, active verification reconciliation, and Pearl
/// Rung-2/3 Min-Cut defensive coverage engine.
#[must_use]
pub fn evaluate_azure_resource_hot_causal_shield(
    input: &AzureResourceHotCausalInput,
    calibration: &mut HotDomainCalibrationState,
    negative_ledger: &NegativeConformanceLedger,
) -> AzureResourceHotCausalReportContract {
    let clean_snapshot = sanitize_and_dedup_snapshot_nodes(&input.snapshot);
    let snapshot = &clean_snapshot;
    let as_of_ms = snapshot.observed_at_ms.max(0);
    let brier_ema = clamp01_finite(calibration.rolling_brier_ema, 0.15);

    // 1. Higher-Order Observer Health (detects telemetry blindspots & stale snapshots!)
    let observer_health = evaluate_observer_hot_health(
        &format!("azure-sub-observer:{}", snapshot.subscription_id),
        input.observer_elapsed_seconds,
        input.observer_covered_seconds,
        Some(snapshot.freshness_seconds as f64),
        input.observer_poll_interval_seconds,
        input.observer_has_error,
        snapshot.nodes.len() as u64,
        1,
        input.observer_lineage_valid,
        false,
    );
    let snapshot_stale = snapshot.freshness_seconds > snapshot.max_freshness_seconds
        || !observer_health.fresh;

    // 2. Adjudicate external read-only probe outcomes (strict as_of & cross-authority)
    let verified_probe_map = adjudicate_read_only_probe_outcomes(&input.probe_outcomes, as_of_ms);

    // 3. Build tri-state Azure resource guard map (Allow / Inhibit / Unknown)
    let guard_map =
        synthesize_tri_state_guard_map(snapshot, &input.guard_states, &verified_probe_map);

    // 4. Temporal Causality (Rung 1.5 Granger + reverse-symmetry + confounder blocking + d-separation)
    let causal_graph = build_azure_security_causal_graph();
    let mut temporal_verdicts = Vec::new();
    let mut causal_verdict_by_resource: BTreeMap<String, (CausalEvidenceGrade, f64)> =
        BTreeMap::new();
    let mut strongest_global_causal_grade = CausalEvidenceGrade::InsufficientEvidence;

    for pair in input.telemetry_pairs.iter().take(MAX_SECURITY_SERIES_PAIRS) {
        let mut tv = infer_temporal_causal_verdict(
            &pair.cause_series,
            &pair.effect_series,
            &pair.confounders,
            &causal_graph,
            as_of_ms,
            pair.max_skew_ms.max(1_000),
            pair.max_lag.clamp(1, 6),
        );

        // If independent read-only probes confirmed a broken guard on the target resource,
        // promote causal evidence grade via `promote_causal_evidence_grade` (Rung 1.5 -> 2/3).
        if let Some(ref res_id) = pair.target_resource_id {
            let mut lineage_keys: Vec<String> = verified_probe_map
                .iter()
                .filter(|((rid, _), absent)| rid == res_id && **absent == Some(true))
                .map(|((_, pkind), _)| format!("probe:{res_id}:{}", pkind.slug()))
                .collect();
            if !lineage_keys.is_empty() && tv.grade == CausalEvidenceGrade::TemporalGrangerSupported {
                lineage_keys.push(format!("telemetry:{}:{}", pair.cause_series.concept, pair.effect_series.concept));
                let promo = InterventionEvidenceInput {
                    independent_lineage_keys: lineage_keys,
                    controlled_reversal_observed: true,
                    canary_or_isolation_cohort_matched: true,
                    shadow_or_unapproved_run: false,
                    competing_hypotheses_unresolved: false,
                };
                tv.grade = promote_causal_evidence_grade(tv.grade, &promo);
            }
        }

        let promoted = matches!(
            tv.grade,
            CausalEvidenceGrade::TemporalGrangerSupported
                | CausalEvidenceGrade::QuasiExperimental
                | CausalEvidenceGrade::InterventionalVerified
        );
        if promoted
            && causal_grade_score(tv.grade) > causal_grade_score(strongest_global_causal_grade)
        {
            strongest_global_causal_grade = tv.grade;
        }
        // Hardened (`HR-03`): record per-resource verdict INCLUDING Confounded / AssociationOnly
        // so a resource explained by a deployment confounder never inherits another resource's grade.
        if let Some(ref res_id) = pair.target_resource_id {
            let score = if promoted {
                (tv.forward_granger_r2_gain.max(0.0) * 1.2).clamp(0.10, 0.95)
            } else {
                0.0
            };
            causal_verdict_by_resource
                .entry(res_id.clone())
                .and_modify(|entry| {
                    if tv.grade == CausalEvidenceGrade::Confounded {
                        // Confounded evidence overrides unverified association but never erases interventional proof
                        if entry.0 != CausalEvidenceGrade::InterventionalVerified {
                            *entry = (CausalEvidenceGrade::Confounded, 0.0);
                        }
                    } else if causal_grade_score(tv.grade) > causal_grade_score(entry.0)
                        && entry.0 != CausalEvidenceGrade::Confounded
                    {
                        *entry = (tv.grade, score);
                    }
                })
                .or_insert((tv.grade, score));
        }

        temporal_verdicts.push(AzureTemporalCausalVerdictContract {
            cause_concept: tv.cause_concept,
            effect_concept: tv.effect_concept,
            evidence_cutoff_ms: tv.evidence_cutoff_ms,
            aligned_samples: tv.aligned_samples,
            optimal_lag_steps: tv.optimal_lag_steps,
            forward_granger_r2_gain: round4(tv.forward_granger_r2_gain),
            reverse_granger_r2_gain: round4(tv.reverse_granger_r2_gain),
            partial_corr_controlled: round4(tv.partial_corr_controlled),
            differencing_applied: tv.differencing_applied,
            confounder_blocked: tv.confounder_blocked,
            unmeasured_confounders: tv.unmeasured_confounders,
            causal_grade: causal_grade_slug(tv.grade).to_string(),
            promoted_to_causal_chain: promoted,
            reason_code: tv.reason_code,
        });
    }

    // 5. Evaluate baseline Security Invariants & build Dynamical Causal Graph over Azure resources
    let invariant_dsl = SecurityInvariantDsl::default();
    let invariant_violations = evaluate_security_invariants(&invariant_dsl, snapshot);
    let violated_invariants_count = invariant_violations.iter().filter(|r| r.violated).count();
    let dynamical_edges = build_dynamical_security_edges(snapshot);
    let crown_jewels: Vec<&SecurityNode> = snapshot
        .nodes
        .iter()
        .filter(|n| n.is_crown_jewel || n.is_evidence_store)
        .collect();
    let (half_width, conformal_sample_count) = conformal_half_width(&input.historical_residuals);
    let total_unmeasured_confounders: usize = temporal_verdicts
        .iter()
        .map(|v| v.unmeasured_confounders.len())
        .sum();

    // Identify deployed Azure resources that could act as unknown-vuln entry/pivot or blindspot targets
    let mut predictions: Vec<AzureUnknownVulnPredictionContract> = Vec::new();
    let mut all_probe_plans: Vec<AzureReadOnlyProbePlanContract> = Vec::new();
    let mut seen_probe_keys: BTreeSet<(String, AzureReadOnlyProbeKind)> = BTreeSet::new();
    let mut neg_blocked_count = 0_usize;

    // Hardened (`AZHC-RT-14`): if observer coverage is insufficient or snapshot is stale,
    // emit a top-priority subscription-level DiagnosticTelemetryWatchdog read-only probe first!
    if snapshot_stale || !observer_health.coverage_sufficient || !observer_health.lineage_valid {
        let observer_blindspot_watchdog_probe = AzureReadOnlyProbePlanContract {
            probe_id: format!(
                "probe-watchdog-{}",
                compute_hot_canonical_digest_hex(&[
                    ("sub", &snapshot.subscription_id),
                    ("kind", AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog.slug()),
                ])
            ),
            hypothesis_id: format!("az-hyp-blindspot-{}", snapshot.subscription_id),
            target_resource_id: snapshot.subscription_id.clone(),
            target_resource_kind: String::from("subscription_control_plane"),
            probe_kind: AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog,
            guard_predicate: format!(
                "{}::diagnostic_settings_and_defender_active",
                snapshot.subscription_id
            ),
            expected_evidence_signal: String::from(
                "provider_observed::diagnostic_telemetry_watchdog",
            ),
            reason_ko: format!(
                "옵저버 사각지대/신선도 저하 감지(커버리지 {:.1}%, stale={}): Diagnostic/Defender 읽기전용 워치독 프로브를 최우선 실행해야 합니다.",
                observer_health.coverage_ratio * 100.0,
                snapshot_stale
            ),
            read_only_guaranteed: true,
            execution_authority: false,
        };
        seen_probe_keys.insert((
            snapshot.subscription_id.clone(),
            AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog,
        ));
        all_probe_plans.push(observer_blindspot_watchdog_probe);
    }

    for (idx, node) in snapshot.nodes.iter().enumerate() {
        if predictions.len() >= MAX_PREDICTIONS_PER_SUBSCRIPTION {
            break;
        }
        if node.kind == SecurityNodeKind::Internet {
            continue;
        }

        // Collect all guard predicates attached to this resource or its outgoing/incoming edges
        let mut resource_guards: BTreeSet<String> = BTreeSet::new();
        for gkey in guard_map.keys() {
            if gkey.starts_with(&format!("{}::", node.node_id)) {
                resource_guards.insert(gkey.clone());
            }
        }
        for edge in &dynamical_edges {
            if edge.from == node.node_id || edge.to == node.node_id {
                for inh in &edge.unless_inhibitors {
                    resource_guards.insert(inh.clone());
                }
            }
        }

        let mut inhibited_guards = Vec::new();
        let mut uncertain_guards = Vec::new();
        let mut absent_guards = Vec::new();
        for gkey in &resource_guards {
            let probe_edge = CausalEdge {
                from: node.node_id.clone(),
                to: node.node_id.clone(),
                weight: 1.0,
                unless_inhibitors: vec![gkey.clone()],
            };
            match evaluate_unless_inhibition(&probe_edge, &guard_map) {
                UnlessVerdict::Inhibit => inhibited_guards.push(gkey.clone()),
                UnlessVerdict::Unknown => uncertain_guards.push(gkey.clone()),
                UnlessVerdict::Allow => absent_guards.push(gkey.clone()),
            }
        }

        // Run Time-Unrolled Nonlinear Dynamical Feedback Simulation (`do(compromise(node) = 1.0)`)
        let mut init_state: BTreeMap<String, f64> = BTreeMap::new();
        for n in &snapshot.nodes {
            init_state.insert(n.node_id.clone(), 0.0);
        }
        let sim_receipt = simulate_time_unrolled_feedback(
            &dynamical_edges,
            &init_state,
            &node.node_id,
            1.0,
            10,
            0.75,
            &guard_map,
        );

        let mut peak_cj_risk = 0.0_f64;
        let mut top_cj_id = node.node_id.clone();
        if let Ok(ref sim) = sim_receipt {
            for cj in &crown_jewels {
                let v = sim
                    .final_values
                    .get(&cj.node_id)
                    .copied()
                    .unwrap_or(0.0)
                    .abs();
                if v > peak_cj_risk {
                    peak_cj_risk = v;
                    top_cj_id = cj.node_id.clone();
                }
            }
        }
        if (node.is_crown_jewel || node.is_evidence_store)
            && (!absent_guards.is_empty() || !uncertain_guards.is_empty())
        {
            peak_cj_risk = peak_cj_risk.max(0.62);
            top_cj_id = node.node_id.clone();
        }

        // Check per-guard probe confirmation / falsification specifically for this deployed resource (`AZHC-RT-11`)
        let mut confirmed_absent_guards: Vec<String> = Vec::new();
        let mut falsified_present_guards: Vec<String> = Vec::new();
        for ((rid, pkind), absent) in &verified_probe_map {
            if rid != &node.node_id {
                continue;
            }
            let gkey = format!("{}::{}", node.node_id, pkind.guard_key());
            match absent {
                Some(true) => confirmed_absent_guards.push(gkey),
                Some(false) => falsified_present_guards.push(gkey),
                None => {}
            }
        }
        let probe_confirmed = !confirmed_absent_guards.is_empty();
        let probe_falsified = !probe_confirmed
            && !falsified_present_guards.is_empty()
            && absent_guards.is_empty()
            && uncertain_guards.is_empty();

        let (res_causal_grade, causal_boost) = if probe_confirmed {
            // Direct independent provider-observed read-only probe confirmation is interventional
            // ground truth and must not be masked by an earlier unconfirmed AssociationOnly entry.
            let boost = causal_verdict_by_resource
                .get(&node.node_id)
                .map_or(0.35, |(_, b)| (*b).max(0.35));
            (CausalEvidenceGrade::InterventionalVerified, boost)
        } else {
            causal_verdict_by_resource
                .get(&node.node_id)
                .copied()
                .unwrap_or((
                    if peak_cj_risk >= 0.35
                        && !absent_guards.is_empty()
                        && strongest_global_causal_grade
                            != CausalEvidenceGrade::InsufficientEvidence
                    {
                        strongest_global_causal_grade
                    } else {
                        CausalEvidenceGrade::AssociationOnly
                    },
                    0.0,
                ))
        };

        let is_exposed_or_uncertain = node.is_internet_exposed
            || node.is_azure_cloud_exposed
            || node.public_network_access_enabled
            || node.local_auth_enabled
            || !node.defender_enabled
            || node.daily_log_quota_capped
            || !uncertain_guards.is_empty()
            || !absent_guards.is_empty()
            || causal_boost > 0.0
            || probe_confirmed;

        if !is_exposed_or_uncertain && !probe_falsified {
            continue;
        }

        let saturation_score = round4(
            (peak_cj_risk.min(1.5) / 1.5 * 0.55
                + (absent_guards.len() as f64 * 0.14).min(0.30)
                + (uncertain_guards.len() as f64 * 0.08).min(0.16)
                + causal_boost * 0.25
                + if probe_confirmed { 0.18 } else { 0.0 })
            .clamp(0.0, 1.0),
        );
        if saturation_score < 0.15 && !probe_falsified {
            continue;
        }

        let hypothesis_kind = if probe_confirmed {
            "probe_confirmed_unknown_exposure"
        } else if !uncertain_guards.is_empty() {
            "uncertain_guard_zero_day_hypothesis"
        } else if causal_boost > 0.0 {
            "temporal_causal_zero_day_chain"
        } else if !node.defender_enabled || node.daily_log_quota_capped {
            "telemetry_blindspot_vulnerability"
        } else {
            "structural_dynamical_zero_day_risk"
        };

        let primary_guard = absent_guards
            .first()
            .or_else(|| uncertain_guards.first())
            .cloned()
            .unwrap_or_else(|| format!("{}::nsg_deny_public_ingress", node.node_id));

        let pattern_sig = format!(
            "azure-res::{}::{}::{}",
            node_kind_slug(node.kind),
            hypothesis_kind,
            primary_guard
                .split("::")
                .nth(1)
                .unwrap_or("guard_unverified")
        );
        let suppressed_by_neg = negative_ledger.is_blocked(&pattern_sig, "INV-HOT-CAUSAL");
        if suppressed_by_neg {
            neg_blocked_count = neg_blocked_count.saturating_add(1);
        }

        // HOT Pre-Reasoning FoK & ToT (Tip-of-the-Tongue epistemic gap detection)
        let total_guards = resource_guards.len().max(1);
        let verified_guards = inhibited_guards.len() + absent_guards.len();
        let matched_concepts = 1_usize
            + usize::from(peak_cj_risk > 0.0)
            + usize::from(causal_boost > 0.0 || violated_invariants_count > 0)
            + usize::from(probe_confirmed || probe_falsified);
        let pre = evaluate_pre_reasoning_meta(
            &format!("az-s1-{}-{}", snapshot.subscription_id, node.node_id),
            matched_concepts,
            4,
            verified_guards,
            total_guards,
            brier_ema,
            u8::try_from(uncertain_guards.len().min(4)).unwrap_or(1),
        );

        let raw_s1_conf = if probe_falsified {
            0.12
        } else {
            clamp01_finite(
                0.35
                    + saturation_score * 0.35
                    + causal_grade_score(res_causal_grade) * 0.25
                    + if probe_confirmed { 0.15 } else { 0.0 },
                0.40,
            )
        };

        // H2 Recurrent Convergence + HOT Binding + Subtractive Risk Gate + Subtractive Rubric
        // Hardened (`AZHC-RT-08`): constitutional floor nodes (audit evidence stores & canaries)
        // and probe-confirmed exposures are NEVER weakened by an active change window.
        let constitutional_floor = is_constitutional_floor_node(node);
        let competing_change_window = !constitutional_floor
            && !probe_confirmed
            && snapshot.active_change_window.as_ref().is_some_and(|cw| {
                as_of_ms >= cw.starts_at_ms
                    && as_of_ms <= cw.ends_at_ms
                    && (cw.scoped_resource_groups.is_empty()
                        || cw
                            .scoped_resource_groups
                            .iter()
                            .any(|rg| rg.eq_ignore_ascii_case(&node.resource_group)))
            });
        let verify_pass_rate = if probe_confirmed {
            Some(0.95)
        } else if probe_falsified {
            Some(0.10)
        } else if causal_boost > 0.0 {
            Some(0.76)
        } else if !absent_guards.is_empty() {
            Some(0.62)
        } else {
            Some(0.34)
        };
        let step_depth = 1_usize
            + usize::from(peak_cj_risk > 0.0)
            + usize::from(causal_boost > 0.0)
            + usize::from(probe_confirmed);
        // Hardened (`AZHC-RT-18`): feed unmeasured confounders into HOT H2 unresolved questions
        let convergence = compute_recurrent_convergence(
            step_depth,
            raw_s1_conf,
            verify_pass_rate,
            uncertain_guards.len()
                + usize::from(snapshot_stale)
                + total_unmeasured_confounders.min(3),
            competing_change_window,
        );

        let mut hot_binding = bind_higher_order_thought(
            &pre,
            raw_s1_conf,
            convergence,
            DEFAULT_IGNITION_THRESHOLD,
            brier_ema,
            (idx as u64).saturating_add(1),
        );

        // Apply subtractive rubric with HOT (`evaluate_subtractive_rubric_with_hot`)
        let mut rubric_scores = BTreeMap::new();
        rubric_scores.insert(
            String::from("causal_grounding"),
            causal_grade_score(res_causal_grade),
        );
        rubric_scores.insert(
            String::from("observer_coverage"),
            if snapshot_stale {
                0.20
            } else {
                observer_health.coverage_ratio
            },
        );
        rubric_scores.insert(
            String::from("guard_evidence_completeness"),
            pre.edge_completeness,
        );
        let mut rubric_thresholds = BTreeMap::new();
        rubric_thresholds.insert(String::from("causal_grounding"), 0.30);
        rubric_thresholds.insert(String::from("observer_coverage"), 0.80);
        rubric_thresholds.insert(String::from("guard_evidence_completeness"), 0.40);

        let rubric = evaluate_subtractive_rubric_with_hot(
            hot_binding.calibrated_confidence,
            &rubric_scores,
            &rubric_thresholds,
            &hot_binding.reasons,
            "odin-unknown-vuln-proposer",
            "forseti-hot-independent-judge",
            &hot_binding,
        );
        hot_binding.calibrated_confidence =
            round4(hot_binding.calibrated_confidence.min(rubric.folded_confidence));
        for r in &rubric.reasons {
            if !hot_binding.reasons.contains(r) {
                hot_binding.reasons.push(r.clone());
            }
        }

        let base_verdict = if probe_falsified || suppressed_by_neg || snapshot_stale {
            GateVerdict::Abstain
        } else {
            GateVerdict::Hil
        };
        let zombie_veto =
            calibration.zero_gain_streak >= 3 || calibration.blind_repeat_streak >= 3;
        let (_adj_v, risk_gate) = apply_hot_subtractive_risk_gate(
            base_verdict,
            raw_s1_conf,
            &hot_binding,
            brier_ema,
            zombie_veto || suppressed_by_neg,
        );

        // Emit Read-Only Verification Probe Plans whenever ToT is active OR guards are Unknown OR observer is blind!
        let mut node_probes = Vec::new();
        if (pre.tot_active || !uncertain_guards.is_empty() || snapshot_stale) && !probe_falsified {
            let candidate_guards: Vec<String> = if !uncertain_guards.is_empty() {
                uncertain_guards.clone()
            } else {
                vec![primary_guard.clone()]
            };
            for gpred in candidate_guards {
                if all_probe_plans.len() >= MAX_PROBE_PLANS_PER_SUBSCRIPTION {
                    break;
                }
                let pkind = probe_kind_for_guard(&gpred, node.kind);
                let dedup_key = (node.node_id.clone(), pkind);
                if seen_probe_keys.insert(dedup_key) {
                    let hyp_id = format!("az-hyp-{}-{}", snapshot.subscription_id, node.node_id);
                    let probe_id = format!(
                        "probe-{}-{}",
                        compute_hot_canonical_digest_hex(&[
                            ("sub", &snapshot.subscription_id),
                            ("res", &node.node_id),
                            ("kind", pkind.slug()),
                        ]),
                        all_probe_plans.len() + 1
                    );
                    let plan = AzureReadOnlyProbePlanContract {
                        probe_id,
                        hypothesis_id: hyp_id,
                        target_resource_id: node.node_id.clone(),
                        target_resource_kind: node_kind_slug(node.kind).to_string(),
                        probe_kind: pkind,
                        guard_predicate: gpred.clone(),
                        expected_evidence_signal: format!("provider_observed::{}", pkind.slug()),
                        reason_ko: format!(
                            "HOT ToT/미확정 가드(`{}`) 검증을 위해 `{}` 대상 무변경 읽기전용 `{}` 프로브 실행 필요",
                            gpred,
                            node.name,
                            pkind.slug()
                        ),
                        read_only_guaranteed: true,
                        execution_authority: false,
                    };
                    node_probes.push(plan.clone());
                    all_probe_plans.push(plan);
                }
            }
        }

        let pred_id = format!(
            "az-hot-pred-{}",
            compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("res", &node.node_id),
                ("hyp", hypothesis_kind),
            ])
        );
        let conf_low = round4((saturation_score - half_width).clamp(0.0, 1.0));
        let conf_high = round4((saturation_score + half_width).clamp(0.0, 1.0));
        let summary_ko = if probe_confirmed {
            format!(
                "[독립 프로브 확정] Azure `{}`({})에서 미지 경로 포화 위험 {:.0}% (신뢰구간 {:.0}~{:.0}%, n={conformal_sample_count}, 인과 등급 `{}`): 즉시 HIL 보호 가드 적용 권고.",
                node.name,
                node.resource_type,
                saturation_score * 100.0,
                conf_low * 100.0,
                conf_high * 100.0,
                causal_grade_slug(res_causal_grade)
            )
        } else if probe_falsified {
            format!(
                "[프로브 반증 완료] Azure `{}`({})의 방어 가드가 정상 동작함을 독립 읽기전용 프로브로 확인하여 오탐 경보를 차단했습니다.",
                node.name, node.resource_type
            )
        } else {
            format!(
                "[HOT×인과 예측] Azure `{}`({}) 미지 취약점 포화 예측 {:.0}% (신뢰구간 {:.0}~{:.0}%, n={conformal_sample_count}, FoK {:.0}%, 미확정 가드 {}건) — 읽기전용 프로브 {}건 자동 계획됨.",
                node.name,
                node.resource_type,
                saturation_score * 100.0,
                conf_low * 100.0,
                conf_high * 100.0,
                pre.fok_score * 100.0,
                uncertain_guards.len(),
                node_probes.len()
            )
        };

        predictions.push(AzureUnknownVulnPredictionContract {
            prediction_id: pred_id,
            subscription_id: snapshot.subscription_id.clone(),
            target_resource_id: node.node_id.clone(),
            target_resource_kind: node_kind_slug(node.kind).to_string(),
            crown_jewel_target: top_cj_id,
            hypothesis_kind: hypothesis_kind.to_string(),
            unknown_pattern_signature: pattern_sig,
            causal_grade: causal_grade_slug(res_causal_grade).to_string(),
            novelty_score: round4(
                (1.0 - pre.edge_completeness * 0.5 + causal_boost * 0.4).clamp(0.0, 1.0),
            ),
            dynamical_saturation_score: saturation_score,
            conformal_lower: conf_low,
            conformal_upper: conf_high,
            inhibited_guards,
            uncertain_guards,
            confirmed_absent_guards,
            falsified_present_guards,
            probe_verified_confirmed: probe_confirmed,
            probe_falsified,
            suppressed_by_negative_conformance: suppressed_by_neg,
            s1_confidence: round4(raw_s1_conf),
            hot_binding,
            risk_gate,
            recommended_probes: node_probes,
            recommended_action_type: action_type_for_guard(&primary_guard).to_string(),
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            summary_ko,
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        });
    }

    // Sort predictions deterministically by risk & confirmation priority
    predictions.sort_by(|a, b| {
        b.probe_verified_confirmed
            .cmp(&a.probe_verified_confirmed)
            .then_with(|| {
                b.dynamical_saturation_score
                    .total_cmp(&a.dynamical_saturation_score)
            })
            .then_with(|| a.prediction_id.cmp(&b.prediction_id))
    });

    // 6. Pearl Rung-2 `do(enable_guard = true)` Counterfactual ITE & Greedy K-Cut Coverage Bundles
    let (coverage_actions, min_cut_bundles) =
        compute_azure_counterfactual_coverage_plan(snapshot, &predictions, &guard_map);

    // 6b. PII / Sensitive Data Exfiltration 56-Pattern HOT x Temporal Causality Reasoning
    let mut existing_probe_ids: BTreeSet<String> = all_probe_plans
        .iter()
        .map(|p| p.probe_id.clone())
        .collect();
    let (pii_findings, extra_pii_probes, pii_patterns_total, pii_patterns_covered) =
        evaluate_pii_exfiltration_hot_causal(
            snapshot,
            &guard_map,
            &temporal_verdicts,
            &mut existing_probe_ids,
        );
    for p in extra_pii_probes {
        if all_probe_plans.len() >= MAX_PROBE_PLANS_PER_SUBSCRIPTION {
            break;
        }
        all_probe_plans.push(p);
    }
    let pii_findings_count = pii_findings.len();

    // 7. Epistemic Empty / Blindspot Adjudication (`verified_empty` vs `incomplete_unverified_empty`)
    let active_preds = predictions
        .iter()
        .filter(|p| !p.probe_falsified && !p.suppressed_by_negative_conformance)
        .count();
    let epistemic_empty_status = resolve_epistemic_empty(
        active_preds as i64,
        observer_health.coverage_sufficient && observer_health.lineage_valid,
        predictions.len() >= MAX_PREDICTIONS_PER_SUBSCRIPTION,
        all_probe_plans.is_empty(),
        snapshot_stale,
        false,
    )
    .unwrap_or("incomplete_unverified_empty")
    .to_string();

    // 8. Two-Phase HOT Pre-Registration Ticket (recorded BEFORE any verification/mitigation step)
    let ignited_count = predictions
        .iter()
        .filter(|p| p.hot_binding.awareness_ignited)
        .count();
    let tot_count = predictions
        .iter()
        .filter(|p| p.hot_binding.tot_active)
        .count();
    let misrep_count = predictions
        .iter()
        .filter(|p| p.hot_binding.misrepresentation_blocked)
        .count();
    let probe_confirmed_count = predictions
        .iter()
        .filter(|p| p.probe_verified_confirmed)
        .count();
    let probe_falsified_count = predictions.iter().filter(|p| p.probe_falsified).count();

    let predicted_coverage_ratio_pct = if active_preds == 0 {
        if epistemic_empty_status == "verified_empty" {
            100.0
        } else {
            round4(observer_health.coverage_ratio * 100.0)
        }
    } else {
        min_cut_bundles
            .last()
            .map_or(0.0, |b| b.combined_risk_reduction_pct)
    };

    let scenario_digest = compute_hot_canonical_digest_hex(&[
        ("sub", &snapshot.subscription_id),
        ("as_of", &as_of_ms.to_string()),
        ("preds", &predictions.len().to_string()),
        ("probes", &all_probe_plans.len().to_string()),
    ]);

    let pre_registration_ticket = input.pre_register_ticket_id.and_then(|tid| {
        if tid == 0 {
            return None;
        }
        let avg_conf = if predictions.is_empty() {
            0.50
        } else {
            predictions
                .iter()
                .map(|p| p.hot_binding.calibrated_confidence)
                .sum::<f64>()
                / (predictions.len() as f64)
        };
        let pred_gain = (predicted_coverage_ratio_pct / 100.0).clamp(0.0, 1.0);
        let ticket = HotPreRegistrationTicketContract {
            ticket_id: tid,
            domain_slug: AZURE_HOT_CAUSAL_DOMAIN_SLUG.to_string(),
            target_scope: snapshot.subscription_id.clone(),
            action_type_id: coverage_actions
                .first()
                .map_or_else(|| String::from("read_only_probe_verification"), |a| a.action_type_id.clone()),
            pre_registered_s1_conf: round4(avg_conf.clamp(0.05, 0.99)),
            predicted_rel_gain: round4(pred_gain),
            scenario_digest: scenario_digest.clone(),
            registered_unix_ms: input.now_unix_ms,
            ttl_ms: DEFAULT_TICKET_TTL_MS,
            execution_authority: false,
        };
        if calibration.register_pre_step_ticket(ticket.clone(), input.now_unix_ms) {
            Some(ticket)
        } else {
            None
        }
    });

    let receipt_digest = compute_hot_canonical_digest_hex(&[
        ("schema", AZURE_HOT_CAUSAL_SCHEMA_VERSION),
        ("sub", &snapshot.subscription_id),
        ("as_of", &as_of_ms.to_string()),
        ("epistemic", &epistemic_empty_status),
        ("scenario", &scenario_digest),
    ]);

    AzureResourceHotCausalReportContract {
        schema_version: AZURE_HOT_CAUSAL_SCHEMA_VERSION.to_string(),
        subscription_id: snapshot.subscription_id.clone(),
        as_of_ms,
        epistemic_empty_status,
        observer_health,
        evaluated_resources_count: snapshot.nodes.len(),
        predictions,
        temporal_causal_verdicts: temporal_verdicts,
        probe_plans: all_probe_plans,
        coverage_actions,
        min_cut_bundles,
        pre_registration_ticket,
        ignited_predictions_count: ignited_count,
        tot_triggered_count: tot_count,
        misrepresentation_blocked_count: misrep_count,
        probe_confirmed_count,
        probe_falsified_count,
        negative_conformance_blocked_count: neg_blocked_count,
        rolling_brier_ema: round4(calibration.rolling_brier_ema),
        zombie_habit_veto: calibration.zero_gain_streak >= 3 || calibration.blind_repeat_streak >= 3,
        paradigm_shift_required: calibration.last_calibration_drift >= DEFAULT_PARADIGM_SHIFT_DRIFT
            || calibration.rolling_brier_ema >= 0.35,
        predicted_coverage_ratio_pct: round4(predicted_coverage_ratio_pct.clamp(0.0, 100.0)),
        pii_exfiltration_patterns_total: pii_patterns_total,
        pii_exfiltration_covered_count: pii_patterns_covered,
        pii_exfiltration_findings_count: pii_findings_count,
        pii_exfiltration_findings: pii_findings,
        receipt_digest,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}


/// Two-Phase External Settlement for Azure Resource HOT × Causality predictions (`self_reward == 0.0`).
/// Records repeatedly falsified patterns into `NegativeConformanceLedger` when probes disprove them.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn settle_azure_hot_causal_ticket(
    calibration: &mut HotDomainCalibrationState,
    negative_ledger: &mut NegativeConformanceLedger,
    ticket_id: u64,
    pre_registered_conf: f64,
    before_risk: f64,
    after_risk: f64,
    external_probe_verified: bool,
    collateral_regression: bool,
    track_key: &str,
    pattern_signature: &str,
    now_unix_ms: u64,
) -> HotPostSettlementContract {
    let meas = ExternalSettlementMeasurement {
        before_loss: if before_risk.is_finite() {
            before_risk.max(0.0)
        } else {
            1.0
        },
        after_loss: if after_risk.is_finite() {
            after_risk.max(0.0)
        } else {
            1.0
        },
        external_holdout_evaluated: external_probe_verified,
        canary_vetoed: collateral_regression,
        collateral_regression,
        proposed_commit: true,
        claimed_self_reward: 0.0,
        evidence_tag: format!("azure-hot-causal:{ticket_id}"),
        track_key: track_key.trim().to_string(),
    };
    let settlement =
        calibration.settle_post_step(ticket_id, pre_registered_conf, &meas, now_unix_ms);

    if settlement.pre_registration_verified
        && (settlement.hot_misrep_veto || settlement.hot_zombie_habit_veto || collateral_regression)
        && !pattern_signature.trim().is_empty()
    {
        negative_ledger.record_rejection(
            pattern_signature,
            "INV-HOT-CAUSAL",
            &settlement.verdict_summary,
            500,
            now_unix_ms,
        );
    }

    settlement
}

/// Computes bitemporal posture drift between two HOT × Causality Azure subscription reports.
/// Hardened (`AZHC-RT-20`): guards against cross-subscription comparisons and time-travel (`head < base`).
#[must_use]
pub fn diff_azure_hot_causal_reports(
    base: &AzureResourceHotCausalReportContract,
    head: &AzureResourceHotCausalReportContract,
) -> AzureHotCausalDriftContract {
    if base.subscription_id != head.subscription_id || head.as_of_ms < base.as_of_ms {
        return AzureHotCausalDriftContract {
            subscription_id: head.subscription_id.clone(),
            base_predictions_count: base.predictions.len(),
            head_predictions_count: head.predictions.len(),
            newly_emerged_predictions: Vec::new(),
            probe_confirmed_predictions: Vec::new(),
            probe_falsified_predictions: Vec::new(),
            remediated_predictions: Vec::new(),
            brier_delta: 0.0,
            coverage_ratio_delta_pct: 0.0,
            posture_regressed: true,
            execution_authority: false,
        };
    }
    let base_ids: BTreeSet<&str> = base
        .predictions
        .iter()
        .filter(|p| !p.probe_falsified)
        .map(|p| p.prediction_id.as_str())
        .collect();
    let head_ids: BTreeSet<&str> = head
        .predictions
        .iter()
        .filter(|p| !p.probe_falsified)
        .map(|p| p.prediction_id.as_str())
        .collect();

    let newly_emerged: Vec<String> = head_ids
        .difference(&base_ids)
        .map(|s| (*s).to_string())
        .collect();
    let remediated: Vec<String> = base_ids
        .difference(&head_ids)
        .map(|s| (*s).to_string())
        .collect();
    let probe_confirmed: Vec<String> = head
        .predictions
        .iter()
        .filter(|p| p.probe_verified_confirmed)
        .map(|p| p.prediction_id.clone())
        .collect();
    let probe_falsified: Vec<String> = head
        .predictions
        .iter()
        .filter(|p| p.probe_falsified)
        .map(|p| p.prediction_id.clone())
        .collect();

    let brier_delta = round4(head.rolling_brier_ema - base.rolling_brier_ema);
    let cov_delta = round4(head.predicted_coverage_ratio_pct - base.predicted_coverage_ratio_pct);
    let posture_regressed = !newly_emerged.is_empty() || cov_delta < -5.0 || brier_delta > 0.10;

    AzureHotCausalDriftContract {
        subscription_id: head.subscription_id.clone(),
        base_predictions_count: base_ids.len(),
        head_predictions_count: head_ids.len(),
        newly_emerged_predictions: newly_emerged,
        probe_confirmed_predictions: probe_confirmed,
        probe_falsified_predictions: probe_falsified,
        remediated_predictions: remediated,
        brier_delta,
        coverage_ratio_delta_pct: cov_delta,
        posture_regressed,
        execution_authority: false,
    }
}

