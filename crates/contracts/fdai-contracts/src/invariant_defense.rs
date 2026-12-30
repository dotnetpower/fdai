// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared Zero-I/O contracts for the unified Invariant Defense architecture
//! spanning Cloud FDAI (`fdai-domain-core`) and On-Premises DFIR / Companion (`fdai-log-win`).
//!
//! Safety and verification invariants enforced across every contract:
//! - Pure-Rust, Zero-I/O data plane (`zero_io_core == true`)
//! - Strict advisory/read-only authority (`execution_authority == false`)
//! - Zero self-generated reward (`self_reward == 0.0`)
//! - Honest epistemic abstention paired with Max-EIG read-only probes
//! - Multi-host clock-skew and coverage uncertainty propagation

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use crate::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};

pub const CONSERVATION_RECEIPT_SCHEMA: &str = "fdai.invariant_conservation_receipt.v1";
pub const INVARIANT_DEFENSE_REPORT_SCHEMA: &str = "fdai.invariant_defense_report.v1";

/// Execution plane where a signal, receipt, or verdict originated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionPlane {
    #[default]
    CloudControlAndData,
    /// Mode A: strictly offline / air-gapped DFIR forensic analyzer (`fdai-log-win`).
    OnPremOfflineDfir,
    /// Mode B: read-only live triage companion / signed probe plan consumer.
    OnPremLiveCompanion,
    /// Fused kill chain spanning On-Premises AD/Windows and Cloud Entra/Azure.
    HybridOnPremToCloud,
}

/// Safety and epistemic invariants attached to every Invariant Defense report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DefenseSafetyInvariants {
    pub zero_io_core: bool,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub honest_abstention_enabled: bool,
    pub clock_skew_propagated: bool,
}

impl Default for DefenseSafetyInvariants {
    fn default() -> Self {
        Self {
            zero_io_core: true,
            execution_authority: false,
            self_reward: 0.0,
            honest_abstention_enabled: true,
            clock_skew_propagated: true,
        }
    }
}

impl DefenseSafetyInvariants {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        self.zero_io_core
            && !self.execution_authority
            && self.self_reward == 0.0
            && self.honest_abstention_enabled
            && self.clock_skew_propagated
    }
}

/// Temporal ordering verdict under multi-host clock-skew uncertainty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalOrdering {
    StrictlyBefore,
    AmbiguousWithinSkew,
    StrictlyAfter,
}

/// Per-host or per-plane clock-skew and telemetry-coverage uncertainty interval.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClockSkewInterval {
    pub host_or_plane: String,
    /// Lower bound of host clock offset relative to reference UTC (milliseconds, `<= 0`).
    pub skew_lower_bound_ms: i64,
    /// Upper bound of host clock offset relative to reference UTC (milliseconds, `>= 0`).
    pub skew_upper_bound_ms: i64,
    /// Observed telemetry coverage ratio in `[0.0, 1.0]`.
    pub coverage_ratio_01: f64,
    /// True if explicit log clearing / audit disablement was observed on this host/plane.
    pub anti_forensics_observed: bool,
}

impl Default for ClockSkewInterval {
    fn default() -> Self {
        Self {
            host_or_plane: String::from("default"),
            skew_lower_bound_ms: 0,
            skew_upper_bound_ms: 0,
            coverage_ratio_01: 1.0,
            anti_forensics_observed: false,
        }
    }
}

impl ClockSkewInterval {
    /// Conservative non-negative tolerance radius (ms) for comparing timestamps against this host.
    #[must_use]
    pub fn effective_tolerance_ms(&self) -> i64 {
        let lo = self.skew_lower_bound_ms.saturating_abs();
        let hi = self.skew_upper_bound_ms.saturating_abs();
        lo.max(hi)
    }

    /// Compare `ts_a` (observed on `self`) against `ts_b` (observed on `other`), accounting for
    /// combined worst-case clock skew bounds.
    #[must_use]
    pub fn compare_timestamps(&self, ts_a: i64, ts_b: i64, other: &Self) -> TemporalOrdering {
        let combined_skew = self
            .effective_tolerance_ms()
            .saturating_add(other.effective_tolerance_ms());
        let delta = ts_b.saturating_sub(ts_a);
        if delta > combined_skew {
            TemporalOrdering::StrictlyBefore
        } else if delta < -combined_skew {
            TemporalOrdering::StrictlyAfter
        } else {
            TemporalOrdering::AmbiguousWithinSkew
        }
    }
}

/// The 6 physical, cryptographic, and information conservation laws enforced across Cloud and On-Premises planes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConservationLawKind {
    /// Law 1: Information Flow Non-Interference / Ticket Birth Conservation
    /// (Cloud secret/PII egress boundary; On-Prem Kerberos 4768 TGT vs 4769/4624 Golden/Silver Ticket).
    InformationFlowNonInterference,
    /// Law 2: Capability Monotonicity
    /// (Cloud RBAC/Entra privilege jump without authorized grant; On-Prem token/process privilege jump).
    CapabilityMonotonicity,
    /// Law 3: No-Miracle Bitemporal Causality
    /// (Effect without causal predecessor; On-Prem NTFS `$SI` vs `$FN` timestomp / Prefetch-USN / EVTX RecordID monotonicity).
    NoMiracleBitemporalCausality,
    /// Law 4: Physical-Log Residual Conservation
    /// (Physical egress/billing/network/DC/Exchange shadow activity contradicting cleared or missing logs).
    PhysicalLogResidual,
    /// Law 5: Cumulative Information Extraction Budget Conservation (Shannon Mutual Information / epsilon-Budget)
    /// (Catches slow zero-violation insider / compromised-session / AI-agent prompt-injection exfiltration).
    InformationExtractionBudget,
    /// Law 6: Cross-Observer Physical Conservation
    /// (Independent 3rd-party observers: FW/DNS/DC/Billing/Raw MFT-USN contradicting host telemetry -> Ring-0/BYOVD/ETW blinding).
    CrossObserverPhysicalConservation,
}

/// Cryptographic Scoped Capability Lease authorizing a bounded maintenance, CI/CD, DR failover,
/// or migration window. Any 1-bit departure outside the signed scope immediately falsifies the lease
/// (catching compromised signed runners while guaranteeing 0% FP on genuine DR/migration).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopedCapabilityLease {
    pub lease_id: String,
    pub issuer: String,
    pub subject_principal: String,
    pub valid_from_ms: i64,
    pub valid_until_ms: i64,
    pub allowed_targets: Vec<String>,
    pub allowed_actions: Vec<String>,
    pub max_taint_sensitivity: u8,
    /// Maximum newly acquired capability bitmask delta permitted vs historical deployments (`0` = no new caps).
    pub max_capability_delta_bits: u32,
    pub max_egress_units: f64,
    pub cryptographic_signature_digest: u64,
    pub signature_verified: bool,
}

/// Borrowed action parameters checked against a signed `ScopedCapabilityLease`.
#[derive(Clone, Copy, Debug)]
pub struct LeaseActionCheck<'a> {
    pub principal: &'a str,
    pub target: &'a str,
    pub action: &'a str,
    pub ts_ms: i64,
    pub taint_sensitivity: u8,
    pub capability_delta_bits: u32,
    pub egress_units: f64,
}

impl ScopedCapabilityLease {
    /// Verify whether a single action stays strictly inside the signed lease envelope.
    #[must_use]
    pub fn permits_action(&self, req: &LeaseActionCheck<'_>) -> bool {
        if !self.signature_verified || self.cryptographic_signature_digest == 0 {
            return false;
        }
        if !self.subject_principal.eq_ignore_ascii_case(req.principal) {
            return false;
        }
        if req.ts_ms < self.valid_from_ms || req.ts_ms > self.valid_until_ms {
            return false;
        }
        if req.taint_sensitivity > self.max_taint_sensitivity {
            return false;
        }
        if req.capability_delta_bits > self.max_capability_delta_bits {
            return false;
        }
        if req.egress_units > self.max_egress_units {
            return false;
        }
        let target_ok = self.allowed_targets.is_empty()
            || self
                .allowed_targets
                .iter()
                .any(|t| t == "*" || t.eq_ignore_ascii_case(req.target));
        let action_ok = self.allowed_actions.is_empty()
            || self
                .allowed_actions
                .iter()
                .any(|a| a == "*" || a.eq_ignore_ascii_case(req.action));
        target_ok && action_ok
    }
}

/// Kind of mathematical witness required before any `ConfirmedAttack` (`PROVEN_VIOLATION`) verdict is permitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofWitnessKind {
    ConservationLawBreach,
    StackelbergCanaryHit,
    ScopedCapabilityLeaseBreach,
    InformationBudgetExceeded,
    CrossObserverResidualDiscrepancy,
    ClosedLoopProbeCorroborated,
    StructuralIrlAndTopologyConjunction,
}

/// Verifiable proof certificate attached to a `PROVEN_VIOLATION` verdict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProofWitness {
    pub witness_id: String,
    pub kind: ProofWitnessKind,
    pub law_or_axis: String,
    pub verifiable_claim: String,
    pub artifact_digest_fnv1a: u64,
    /// Anytime-valid e-value (Bayes factor / martingale wealth; `>= 20.0` corresponds to `alpha <= 0.05`).
    pub e_value: f64,
}

impl ProofWitness {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.witness_id.trim().is_empty()
            && !self.verifiable_claim.trim().is_empty()
            && self.e_value.is_finite()
            && self.e_value >= 1.0
    }
}

/// Stackelberg Zero-FP Canary / Honeytoken placement proposal synthesized along Dinic Min-Cut chokepoints.
/// Mathematically unreachable by benign workflows (`benign_reachability_prob == 0.0`) so any touch yields
/// immediate `PROVEN_VIOLATION` with 0% FP.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StackelbergCanaryPlacement {
    pub canary_id: String,
    pub target_node_id: String,
    pub edge_id: String,
    pub decoy_kind: String,
    pub benign_reachability_prob: f64,
    pub adversary_interception_gain_01: f64,
    pub deployment_proposal_readonly: String,
    pub execution_authority: bool,
}

impl StackelbergCanaryPlacement {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.benign_reachability_prob == 0.0
            && self.adversary_interception_gain_01.is_finite()
            && (0.0..=1.0).contains(&self.adversary_interception_gain_01)
    }
}

/// Explicit observability blind-spot contract emitted whenever neither primary telemetry nor
/// independent 3rd-party cross-observers cover an asset/plane -> prevents silent false negatives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservabilityBlindSpotContract {
    pub blind_spot_id: String,
    pub plane: ExecutionPlane,
    pub scope_entity: String,
    pub missing_observers: Vec<String>,
    pub recommended_observer_or_canary: String,
    pub rationale_en: String,
    pub rationale_ko: String,
}

/// Update-in-Place Evidence Ledger record guaranteeing 0% duplicate over-alerting:
/// subsequent events on the same root cause monotonically update `revision` without creating a new alert;
/// operators are re-notified ONLY when `min_cut_plan_digest_fnv1a` changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceLedgerEntry {
    pub ledger_id: String,
    pub root_cause_pivot: String,
    pub revision: u64,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub total_merged_events: usize,
    pub min_cut_plan_digest_fnv1a: u64,
    pub renotify_operator_required: bool,
    pub renotify_reason: String,
}

/// Formal Bounded-Model-Checker counterexample: an attack path to a crown jewel that could evade
/// currently monitored conservation laws unless a canary or invariant closes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormalCounterexampleEscape {
    pub counterexample_id: String,
    pub entry_node: String,
    pub crown_jewel_node: String,
    pub evading_path_nodes: Vec<String>,
    pub bypassed_laws: Vec<String>,
    pub remediation_kind: String,
    pub recommended_canary_or_invariant: String,
}

/// Closed-loop read-only probe result fed back into Active Inference for exact Bayesian posterior convergence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProbeObservationResult {
    pub probe_id: String,
    pub target_scope: String,
    pub observed_supports_attack: bool,
    pub likelihood_ratio_pos: f64,
    pub likelihood_ratio_neg: f64,
    pub corroborated_artifact_summary: String,
}

/// Adaptive Conformal Inference (Gibbs-Candes ACI) + Byzantine-Robust baseline health summary.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AciCalibrationSummary {
    pub alpha_target: f64,
    pub adaptive_threshold: f64,
    pub max_e_value_observed: f64,
    pub baseline_poisoning_rejected_count: usize,
    pub meta_conservation_healthy: bool,
}

/// Wire-portable conservation violation receipt shared between `fdai-log-win` and Cloud FDAI
/// for deterministic verification and On-Prem <-> Cloud hybrid kill-chain fusion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConservationViolationReceipt {
    pub receipt_id: String,
    pub schema_version: String,
    pub plane: ExecutionPlane,
    pub law: ConservationLawKind,
    pub tenant_or_domain: String,
    pub host_or_resource_id: String,
    pub actor_principal: String,
    pub target_entity: String,
    pub event_time_ms: i64,
    pub knowledge_time_ms: i64,
    pub clock_skew_tolerance_ms: i64,
    pub residual_magnitude: f64,
    pub causal_chain_ids: Vec<String>,
    pub cross_plane_pivot_keys: Vec<String>,
    pub counterfactual_survived: bool,
    pub confounder_falsified: bool,
    pub summary_en: String,
    pub summary_ko: String,
    pub canonical_digest_fnv1a: u64,
    pub execution_authority: bool,
}

impl ConservationViolationReceipt {
    /// Compute deterministic FNV-1a digest over canonical JCS key-value fields.
    #[must_use]
    pub fn compute_digest(&self) -> u64 {
        let ev_s = self.event_time_ms.to_string();
        let kn_s = self.knowledge_time_ms.to_string();
        let res_s = format!("{:.6}", self.residual_magnitude);
        let law_s = format!("{:?}", self.law);
        let plane_s = format!("{:?}", self.plane);
        let bytes = canonical_kv_jcs_bytes(&[
            ("actor_principal", &self.actor_principal),
            ("event_time_ms", &ev_s),
            ("host_or_resource_id", &self.host_or_resource_id),
            ("knowledge_time_ms", &kn_s),
            ("law", &law_s),
            ("plane", &plane_s),
            ("receipt_id", &self.receipt_id),
            ("residual_magnitude", &res_s),
            ("schema_version", &self.schema_version),
            ("target_entity", &self.target_entity),
            ("tenant_or_domain", &self.tenant_or_domain),
        ]);
        canonical_digest_fnv1a64(&bytes)
    }

    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.schema_version == CONSERVATION_RECEIPT_SCHEMA
            && self.residual_magnitude.is_finite()
            && self.residual_magnitude >= 0.0
            && self.canonical_digest_fnv1a == self.compute_digest()
    }
}

/// Read-only epistemic probe channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeChannelKind {
    AzureReadOnlyApi,
    WindowsReadOnlyPowerShellTriage,
    AdReadOnlyLdapAclSnapshot,
    HostArtifactHashReadOnly,
    FrontierCanaryDeployProposal,
}

/// Active-Inference Max-EIG epistemic probe plan emitted when uncertainty prevents a safe verdict
/// or when targeted corroboration will decisively collapse competing hypotheses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EpistemicProbePlan {
    pub probe_id: String,
    pub plane: ExecutionPlane,
    pub channel: ProbeChannelKind,
    pub target_scope: String,
    pub expected_information_gain_bits: f64,
    pub ambiguity_hypothesis_a: String,
    pub ambiguity_hypothesis_b: String,
    pub read_only_command_or_query: String,
    pub requires_explicit_operator_approval: bool,
    pub execution_authority: bool,
}

impl EpistemicProbePlan {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.expected_information_gain_bits.is_finite()
            && self.expected_information_gain_bits >= 0.0
            && !self.probe_id.trim().is_empty()
    }
}

/// Result of 3-way counterfactual self-falsification and adversarial confounder falsification.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CounterfactualFalsificationReceipt {
    /// Check 1: Expected benign administrative/CI/backup footprint is absent or contradicted.
    pub expected_benign_footprint_rejected: bool,
    /// Check 2: Causal hole / log wipe is corroborated by physical or cross-host shadow residual.
    pub causal_hole_or_residual_confirmed: bool,
    /// Check 3: Time-reversal symmetry breaks cleanly outside combined clock-skew uncertainty.
    pub time_reversal_asymmetry_holds: bool,
    /// True if an actor/context claims to be maintenance, CI/CD, backup, or Patch Tuesday.
    pub confounder_claim_present: bool,
    /// True ONLY if independent out-of-band / physical corroboration proves genuine benign ops.
    pub confounder_out_of_band_verified: bool,
    /// True if a confounder label was claimed WITHOUT out-of-band corroboration alongside a violation.
    pub confounder_spoofing_detected: bool,
    /// Final survival verdict: true iff attack hypothesis survives all applicable falsifiers.
    pub verdict_survived: bool,
    pub rationale: String,
}

/// MaxEnt Inverse Reinforcement Learning trajectory intent score (LOTL / slow campaign detection).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdversaryIntentIrlScore {
    pub actor_or_session: String,
    pub trajectory_len: usize,
    pub latent_adversary_utility: f64,
    pub benign_baseline_utility: f64,
    /// Positive LLR indicates adversary-aligned reward structure over benign administrative baselines.
    pub log_likelihood_ratio: f64,
    pub dominant_intent_phase: String,
    /// Change-window sensitivity multiplier (`>= 1.0`, heightened during Patch Tuesday / change windows).
    pub change_window_multiplier: f64,
}

/// Topological Data Analysis (Filtration Persistent Homology + Exact 1-Wasserstein) summary.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TopologyBettiSummary {
    pub betti_0_components: usize,
    pub betti_1_cycles: usize,
    pub baseline_betti_0: usize,
    pub baseline_betti_1: usize,
    pub persistence_wasserstein_shift: f64,
    pub phase_transition_detected: bool,
    #[serde(default)]
    pub persistence_diagram_h0_count: usize,
    #[serde(default)]
    pub persistence_diagram_h1_count: usize,
    #[serde(default)]
    pub exact_wasserstein_1_distance: f64,
    #[serde(default)]
    pub bottleneck_distance: f64,
}

/// Attack-path invariant synthesized by offline Breaker<->Defender Digital Twin self-play.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwinDiscoveredInvariant {
    pub invariant_id: String,
    pub attack_path_nodes: Vec<String>,
    pub minimal_violation_predicate: String,
    pub blast_radius_assets: usize,
    pub matched_in_second_pass: bool,
}

/// Single surgical edge in a Pearl Rung-2 Min-Cut counterfactual containment plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContainmentCutEdge {
    pub edge_id: String,
    pub source_node: String,
    pub target_node: String,
    pub action_kind: String,
    pub attack_paths_severed: usize,
    pub business_service_impact_01: f64,
}

/// Counterfactual Min-Cut containment bundle (global Dinic weighted min-cut, `<= 3` surgical cuts
/// minimizing business impact).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContainmentCutPlan {
    pub plan_id: String,
    pub cuts: Vec<ContainmentCutEdge>,
    pub total_attack_paths_before: usize,
    pub residual_attack_paths_after: usize,
    pub total_business_impact_01: f64,
    pub execution_authority: bool,
    #[serde(default)]
    pub is_global_dinic_min_cut: bool,
    #[serde(default)]
    pub min_cut_max_flow_capacity: f64,
}

impl ContainmentCutPlan {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.cuts.len() <= 3
            && self.residual_attack_paths_after <= self.total_attack_paths_before
            && self.total_business_impact_01.is_finite()
            && self.total_business_impact_01 >= 0.0
    }

    /// Deterministic FNV-1a digest over the surgical cut set for Update-in-Place Ledger change detection.
    #[must_use]
    pub fn plan_digest(&self) -> u64 {
        let mut ids: Vec<&str> = self.cuts.iter().map(|c| c.edge_id.as_str()).collect();
        ids.sort_unstable();
        let joined = ids.join("|");
        let res_s = self.residual_attack_paths_after.to_string();
        let bytes = canonical_kv_jcs_bytes(&[
            ("cuts", &joined),
            ("residual_after", &res_s),
        ]);
        canonical_digest_fnv1a64(&bytes)
    }
}

/// Hybrid kill-chain bridge linking an On-Premises conservation receipt to a Cloud identity/resource event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HybridKillChainLink {
    pub link_id: String,
    pub onprem_receipt_id: String,
    pub cloud_receipt_id: String,
    pub shared_pivot_key: String,
    pub delta_ms: i64,
    pub clock_skew_safe: bool,
    pub narrative_en: String,
    pub narrative_ko: String,
}

/// Proof-carrying 4-state epistemic decision emitted by the Invariant Defense engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvariantDecision {
    /// `PROVEN_VIOLATION`: backed by >= 1 verifiable structural proof witness.
    ConfirmedAttack,
    /// `EPISTEMIC_INCONCLUSIVE`: ambiguous overlap -> honest abstention + Closed-Loop Max-EIG probe.
    AbstainNeedsProbe,
    /// `PROVEN_BENIGN`: verified Scoped Capability Lease or invariant benign envelope.
    RefutedBenign,
    /// `OBSERVABILITY_BLIND_SPOT`: neither primary telemetry nor 3rd-party cross-observers exist.
    ObservabilityBlindSpot,
}

impl InvariantDecision {
    #[must_use]
    pub const fn epistemic_code(self) -> &'static str {
        match self {
            Self::ConfirmedAttack => "PROVEN_VIOLATION",
            Self::AbstainNeedsProbe => "EPISTEMIC_INCONCLUSIVE",
            Self::RefutedBenign => "PROVEN_BENIGN",
            Self::ObservabilityBlindSpot => "OBSERVABILITY_BLIND_SPOT",
        }
    }
}

/// Single consolidated root-cause incident verdict (Hub-Cut + Update-in-Place Ledger).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsolidatedIncidentVerdict {
    pub incident_id: String,
    pub decision: InvariantDecision,
    #[serde(default)]
    pub epistemic_state: String,
    pub plane: ExecutionPlane,
    pub severity: String,
    pub root_cause_pivot: String,
    pub patient_zero_entity: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub merged_raw_signal_count: usize,
    pub suppressed_duplicate_count: usize,
    pub free_energy_score: f64,
    pub confidence_01: f64,
    #[serde(default)]
    pub aci_e_value: f64,
    pub conservation_receipts: Vec<ConservationViolationReceipt>,
    #[serde(default)]
    pub proof_witnesses: Vec<ProofWitness>,
    pub counterfactual: CounterfactualFalsificationReceipt,
    pub irl_score: Option<AdversaryIntentIrlScore>,
    pub containment_plan: Option<ContainmentCutPlan>,
    pub epistemic_probes: Vec<EpistemicProbePlan>,
    #[serde(default)]
    pub evidence_ledger: Option<EvidenceLedgerEntry>,
    pub narrative_en: String,
    pub narrative_ko: String,
}

/// Unified Invariant Defense evaluation report for both Cloud FDAI and `fdai-log-win`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InvariantDefenseReport {
    pub schema: String,
    pub plane: ExecutionPlane,
    pub invariants: DefenseSafetyInvariants,
    pub consolidated_incidents: Vec<ConsolidatedIncidentVerdict>,
    pub confirmed_attack_count: usize,
    pub abstained_probe_count: usize,
    pub refuted_benign_count: usize,
    #[serde(default)]
    pub blind_spot_count: usize,
    pub raw_signals_ingested: usize,
    pub over_alert_compression_ratio: f64,
    pub topology_betti: TopologyBettiSummary,
    pub twin_invariants: Vec<TwinDiscoveredInvariant>,
    pub epistemic_probe_plans: Vec<EpistemicProbePlan>,
    pub hybrid_fusion_links: Vec<HybridKillChainLink>,
    #[serde(default)]
    pub blind_spots: Vec<ObservabilityBlindSpotContract>,
    #[serde(default)]
    pub stackelberg_canaries: Vec<StackelbergCanaryPlacement>,
    #[serde(default)]
    pub counterexample_escapes: Vec<FormalCounterexampleEscape>,
    #[serde(default)]
    pub evidence_ledger_entries: Vec<EvidenceLedgerEntry>,
    #[serde(default)]
    pub aci_calibration: AciCalibrationSummary,
    #[serde(default)]
    pub formal_invariants_hold: bool,
}

impl Default for InvariantDefenseReport {
    fn default() -> Self {
        Self {
            schema: String::from(INVARIANT_DEFENSE_REPORT_SCHEMA),
            plane: ExecutionPlane::CloudControlAndData,
            invariants: DefenseSafetyInvariants::default(),
            consolidated_incidents: Vec::new(),
            confirmed_attack_count: 0,
            abstained_probe_count: 0,
            refuted_benign_count: 0,
            blind_spot_count: 0,
            raw_signals_ingested: 0,
            over_alert_compression_ratio: 1.0,
            topology_betti: TopologyBettiSummary::default(),
            twin_invariants: Vec::new(),
            epistemic_probe_plans: Vec::new(),
            hybrid_fusion_links: Vec::new(),
            blind_spots: Vec::new(),
            stackelberg_canaries: Vec::new(),
            counterexample_escapes: Vec::new(),
            evidence_ledger_entries: Vec::new(),
            aci_calibration: AciCalibrationSummary {
                alpha_target: 0.05,
                adaptive_threshold: 1.0,
                max_e_value_observed: 1.0,
                baseline_poisoning_rejected_count: 0,
                meta_conservation_healthy: true,
            },
            formal_invariants_hold: true,
        }
    }
}

impl InvariantDefenseReport {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        self.schema == INVARIANT_DEFENSE_REPORT_SCHEMA
            && self.invariants.invariants_hold()
            && self.consolidated_incidents.iter().all(|inc| {
                let witness_ok = inc.decision != InvariantDecision::ConfirmedAttack
                    || (!inc.proof_witnesses.is_empty()
                        && inc.proof_witnesses.iter().all(ProofWitness::invariants_hold));
                witness_ok
                    && inc
                        .conservation_receipts
                        .iter()
                        .all(ConservationViolationReceipt::invariants_hold)
                    && inc
                        .epistemic_probes
                        .iter()
                        .all(EpistemicProbePlan::invariants_hold)
                    && inc
                        .containment_plan
                        .as_ref()
                        .is_none_or(ContainmentCutPlan::invariants_hold)
            })
            && self
                .epistemic_probe_plans
                .iter()
                .all(EpistemicProbePlan::invariants_hold)
            && self
                .stackelberg_canaries
                .iter()
                .all(StackelbergCanaryPlacement::invariants_hold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_skew_interval_distinguishes_strict_ordering_from_ambiguous_overlap() {
        let host_a = ClockSkewInterval {
            host_or_plane: String::from("DC01"),
            skew_lower_bound_ms: -1_500,
            skew_upper_bound_ms: 1_500,
            coverage_ratio_01: 1.0,
            anti_forensics_observed: false,
        };
        let host_b = ClockSkewInterval {
            host_or_plane: String::from("APP01"),
            skew_lower_bound_ms: -2_000,
            skew_upper_bound_ms: 2_000,
            coverage_ratio_01: 0.95,
            anti_forensics_observed: false,
        };
        // Combined skew = 3500ms
        assert_eq!(
            host_a.compare_timestamps(10_000, 12_500, &host_b),
            TemporalOrdering::AmbiguousWithinSkew
        );
        assert_eq!(
            host_a.compare_timestamps(10_000, 15_000, &host_b),
            TemporalOrdering::StrictlyBefore
        );
        assert_eq!(
            host_a.compare_timestamps(15_000, 10_000, &host_b),
            TemporalOrdering::StrictlyAfter
        );
    }

    #[test]
    fn conservation_receipt_digest_and_invariants_are_deterministic_and_fail_closed() {
        let mut r = ConservationViolationReceipt {
            receipt_id: String::from("CVR-001"),
            schema_version: String::from(CONSERVATION_RECEIPT_SCHEMA),
            plane: ExecutionPlane::OnPremOfflineDfir,
            law: ConservationLawKind::InformationFlowNonInterference,
            tenant_or_domain: String::from("corp.local"),
            host_or_resource_id: String::from("DC01"),
            actor_principal: String::from("krbtgt_forged"),
            target_entity: String::from("cifs/FILESRV01"),
            event_time_ms: 1_760_000_000_000,
            knowledge_time_ms: 1_760_000_001_000,
            clock_skew_tolerance_ms: 2_000,
            residual_magnitude: 1.0,
            causal_chain_ids: vec![String::from("ev-4769-1")],
            cross_plane_pivot_keys: vec![String::from("sid:S-1-5-21-1001-500")],
            counterfactual_survived: true,
            confounder_falsified: true,
            summary_en: String::from("TGS without prior TGT"),
            summary_ko: String::from("선행 TGT 없는 TGS 발급"),
            canonical_digest_fnv1a: 0,
            execution_authority: false,
        };
        r.canonical_digest_fnv1a = r.compute_digest();
        assert!(r.invariants_hold());

        // Tampering with execution_authority or residual fails closed
        let mut bad_auth = r.clone();
        bad_auth.execution_authority = true;
        assert!(!bad_auth.invariants_hold());

        let mut tampered = r.clone();
        tampered.residual_magnitude = 0.5;
        assert!(!tampered.invariants_hold());
    }
}
