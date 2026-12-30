// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-I/O Higher-Order Thought (HOT) + Pearl Rung 1-3 Causal Ontology Vulnerability Reasoner.
//!
//! Bridges FDAI's second-order metacognitive monitor (`higher_order_monitor`) and Pearl Rung 1-3
//! causal graph engine (`causal_ontology`) directly into SAST, SCA, and Container Image security:
//! 1. **HOT FoK/ToT & S1->H2 Binding**: Measures evidence edge completeness and recurrent
//!    convergence across code-flow steps, SMT proofs, ELF/SCA reachability, and ontology links;
//!    blocks overclaiming (`misrepresentation_blocked=true`) and enforces Subtractive-Only gating.
//! 2. **Multi-Hop Ontology Chained Attack Paths (up to 6 hops)**: Traverses live
//!    `Code/Image -> Workload -> Identity(MI/SA) -> RBAC/Role -> CrownJewel(KeyVault/SQL/Storage)`
//!    subgraphs with cycle defense and Pearl 3-valued `unless` inhibition (`Allow`/`Inhibit`/`Unknown`).
//!    Unobserved/unknown controls NEVER suppress risk (Fail-Closed).
//! 3. **Pearl Rung-2 `do(fix)` & Counterfactual Min-Cut Remediation**: Compiles discovered attack
//!    paths into a `CausalGraph` DAG and ranks single interventions by Individual Treatment Effect
//!    (`risk_reduction_ite`) to isolate the minimum-cut remediation set.
//!
//! Hard Constitutional Invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0`.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::code_security_hot::{
    ChainedAttackPathContract, CodeSecurityHotVerdictContract,
    CounterfactualRemediationContract, CrownJewelBlastRadiusContract,
    HotVulnerabilityCalibrationContract, MinCutBundleContract,
};
use fdai_contracts::higher_order_monitor::{
    HotPostSettlementContract, HotPreRegistrationTicketContract,
};

use crate::code_security_ontology_bridge::is_non_workload_scope_type;
use crate::higher_order_monitor::{
    apply_hot_subtractive_risk_gate, bind_higher_order_thought, clamp01_finite,
    compute_hot_canonical_digest_hex, compute_recurrent_convergence, evaluate_pre_reasoning_meta,
    round4, ExternalSettlementMeasurement, HotDomainCalibrationState, DEFAULT_IGNITION_THRESHOLD,
    DEFAULT_TICKET_TTL_MS,
};
use crate::GateVerdict;

pub(super) const MAX_ATTACK_PATH_HOPS: usize = 6;
/// Resources that a path search accepts. More are ignored.
pub const MAX_GRAPH_NODES: usize = 20_000;
pub const MAX_PATHS_PER_FINDING: usize = 8;
pub const MAX_TOTAL_ATTACK_PATHS: usize = 256;

/// Live ontology node projected from `ontology_resource` for security attack-path reasoning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OntologySecurityNode {
    pub resource_id: String,
    pub name: String,
    pub resource_type: String,
    pub internet_exposed: bool,
    /// Three-valued WAF control observation: `Some(true)` proven active, `Some(false)` absent, `None` unobserved.
    pub waf_protected: Option<bool>,
    /// Three-valued NetworkPolicy / PrivateLink isolation: `Some(true)` enforced, `Some(false)` open, `None` unobserved.
    pub network_policy_enforced: Option<bool>,
    pub is_crown_jewel: bool,
    pub repo_hint: String,
    pub image_digest: String,
}

/// Directed relationship projected from `ontology_link` (`DEPLOYED_AS`, `USES_IDENTITY`, `HAS_ROLE`, `ACCESSES`, etc.).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OntologySecurityEdge {
    pub src_id: String,
    pub dst_id: String,
    pub relation_type: String,
    pub inhibitor_key: Option<String>,
}

/// Finding input fed into the HOT + Causal Ontology security reasoner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SecurityFindingSignal {
    pub finding_id: String,
    pub rule_id: String,
    pub repository: String,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub is_kev: bool,
    pub s1_confidence: f64,
    pub code_flow_steps: usize,
    pub smt_verified: bool,
    pub code_or_elf_reachable: bool,
    pub image_digest: String,
    pub package_name: String,
    pub has_competing_sanitizer_hypothesis: bool,
    pub repeated_unimproved_scans: u32,
    pub causal_verdict: String,
    pub causal_pn: f64,
    pub causal_ps: f64,
    pub bipolar_support_damped: f64,
    pub bipolar_refute_damped: f64,
    pub net_bipolar_margin: f64,
    pub distinct_support_lineages: u8,
    pub distinct_refute_lineages: u8,
    pub lexical_certain_blocked: bool,
    pub chokepoint_id: String,
    pub cwe_pillar: String,
    pub unless_prevention_gap: String,
    pub spoofed_sanitizer_detected: bool,
    pub deployed_workloads: Vec<String>,
    pub cwe_ids: Vec<String>,
    pub cve_ids: Vec<String>,
    pub purl: String,
    pub msrc_exploited: bool,
}

/// Complete HOT + Multi-Hop Ontology + Counterfactual Remediation evaluation bundle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HotOntologySecurityReport {
    pub verdicts: Vec<CodeSecurityHotVerdictContract>,
    pub attack_paths: Vec<ChainedAttackPathContract>,
    pub counterfactual_remediations: Vec<CounterfactualRemediationContract>,
    pub min_cut_bundles: Vec<MinCutBundleContract>,
    pub crown_jewel_blast_radius: Vec<CrownJewelBlastRadiusContract>,
    pub calibration: HotVulnerabilityCalibrationContract,
}

/// Historical external adjudication record used to calibrate HOT Brier EMA honestly.
#[derive(Clone, Debug, PartialEq)]
pub struct AdjudicationOutcomeSignal {
    pub predicted_confidence: f64,
    /// `true` if externally confirmed as True Positive / Fixed; `false` if False Positive / Rejected.
    pub confirmed_true_positive: bool,
}

/// Computes genuine rolling Brier EMA (`(p - y)^2`) from historical external adjudications.
/// Returns `(brier_ema, settled_count, source_label)`.
#[must_use]
pub fn compute_adjudication_brier_ema(
    outcomes: &[AdjudicationOutcomeSignal],
    fallback_prior: f64,
) -> (f64, usize, String) {
    let prior = round4(clamp01_finite(fallback_prior, 0.14));
    if outcomes.is_empty() {
        return (prior, 0, String::from("cold_start_prior"));
    }
    let alpha = 0.22_f64;
    let mut ema = prior;
    let mut count = 0_usize;
    for o in outcomes {
        let p = clamp01_finite(o.predicted_confidence, 0.5);
        let y = if o.confirmed_true_positive { 1.0 } else { 0.0 };
        let brier = (p - y) * (p - y);
        ema = if count == 0 {
            brier
        } else {
            alpha * brier + (1.0 - alpha) * ema
        };
        count += 1;
    }
    (round4(clamp01_finite(ema, prior)), count, String::from("live_adjudication_holdout"))
}

/// Registers a Two-Phase HOT Pre-Registration ticket BEFORE applying a security remediation pack.
#[must_use]
pub fn create_security_prereg_ticket(
    state: &mut HotDomainCalibrationState,
    ticket_id: u64,
    target_scope: &str,
    action_type_id: &str,
    predicted_s1_conf: f64,
    predicted_risk_reduction: f64,
    now_unix_ms: u64,
) -> Option<HotPreRegistrationTicketContract> {
    let digest = compute_hot_canonical_digest_hex(&[
        ("scope", target_scope),
        ("action", action_type_id),
        ("gain", &format!("{predicted_risk_reduction:.4}")),
    ]);
    let ticket = HotPreRegistrationTicketContract {
        ticket_id,
        domain_slug: String::from("code-security-hot-ontology"),
        target_scope: target_scope.to_owned(),
        action_type_id: action_type_id.to_owned(),
        pre_registered_s1_conf: clamp01_finite(predicted_s1_conf, 0.50).clamp(0.05, 0.99),
        predicted_rel_gain: clamp01_finite(predicted_risk_reduction, 0.0),
        scenario_digest: digest,
        registered_unix_ms: now_unix_ms,
        ttl_ms: DEFAULT_TICKET_TTL_MS,
        execution_authority: false,
    };
    if state.register_pre_step_ticket(ticket.clone(), now_unix_ms) {
        Some(ticket)
    } else {
        None
    }
}

/// Settles a pre-registered remediation ticket strictly against external post-scan verification
/// (`claimed_self_reward` and `self_reward` are constitutionally pinned to `0.0`).
#[must_use]
pub fn settle_security_prereg_ticket(
    state: &mut HotDomainCalibrationState,
    ticket_id: u64,
    target_scope: &str,
    before_risk: f64,
    after_risk: f64,
    evidence_tag: &str,
    now_unix_ms: u64,
) -> HotPostSettlementContract {
    let meas = ExternalSettlementMeasurement {
        before_loss: before_risk.max(0.0),
        after_loss: after_risk.max(0.0),
        external_holdout_evaluated: true,
        canary_vetoed: false,
        collateral_regression: after_risk > before_risk,
        proposed_commit: true,
        claimed_self_reward: 0.0,
        evidence_tag: evidence_tag.to_owned(),
        track_key: target_scope.to_owned(),
    };
    state.settle_post_step(ticket_id, 0.75, &meas, now_unix_ms)
}

pub(super) fn normalize_repo_slug(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(".git")
        .trim_start_matches("https://github.com/")
        .trim_start_matches("http://github.com/")
        .to_ascii_lowercase()
}

pub(super) struct OntologyAnchorIndex<'a> {
    nodes: Vec<&'a OntologySecurityNode>,
    by_digest: BTreeMap<String, Vec<usize>>,
    by_repo_exact: BTreeMap<String, Vec<usize>>,
    by_workload_name: BTreeMap<String, Vec<usize>>,
}

impl<'a> OntologyAnchorIndex<'a> {
    fn build(raw_nodes: &'a [OntologySecurityNode]) -> Self {
        let mut nodes: Vec<&'a OntologySecurityNode> = Vec::with_capacity(raw_nodes.len().min(MAX_GRAPH_NODES));
        let mut by_digest: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_repo_exact: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_workload_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for n in raw_nodes.iter().take(MAX_GRAPH_NODES) {
            if n.resource_id.trim().is_empty() { continue; }
            let idx = nodes.len();
            nodes.push(n);
            if is_non_workload_scope_type(&n.resource_type, &n.resource_id) { continue; }
            if !n.image_digest.trim().is_empty() {
                by_digest.entry(n.image_digest.trim().to_ascii_lowercase()).or_default().push(idx);
            }
            let rh = normalize_repo_slug(&n.repo_hint);
            if !rh.is_empty() {
                by_repo_exact.entry(rh.clone()).or_default().push(idx);
                if let Some((_, short_repo)) = rh.rsplit_once('/') {
                    if short_repo.len() >= 3 && !matches!(short_repo, "fdai" | "app" | "main" | "repo") {
                        by_repo_exact.entry(short_repo.to_owned()).or_default().push(idx);
                    }
                }
            }
            let nlow = n.name.trim().to_ascii_lowercase();
            if nlow.len() >= 3 && !matches!(nlow.as_str(), "fdai" | "default" | "prod" | "dev" | "test") {
                by_workload_name.entry(nlow).or_default().push(idx);
            }
            by_workload_name.entry(n.resource_id.trim().to_ascii_lowercase()).or_default().push(idx);
        }
        Self { nodes, by_digest, by_repo_exact, by_workload_name }
    }

    fn find_anchors(&self, sig: &SecurityFindingSignal) -> Vec<(&'a OntologySecurityNode, &'static str)> {
        let mut scored: BTreeMap<usize, (usize, &'static str)> = BTreeMap::new();
        if !sig.image_digest.trim().is_empty() {
            if let Some(hits) = self.by_digest.get(&sig.image_digest.trim().to_ascii_lowercase()) {
                for &idx in hits { scored.insert(idx, (100, "explicit_digest")); }
            }
        }
        for wl in &sig.deployed_workloads {
            if let Some(hits) = self.by_workload_name.get(&wl.trim().to_ascii_lowercase()) {
                for &idx in hits { scored.entry(idx).or_insert((80, "explicit_workload")); }
            }
        }
        let repo_norm = normalize_repo_slug(&sig.repository);
        if !repo_norm.is_empty() {
            if let Some(hits) = self.by_repo_exact.get(&repo_norm) {
                for &idx in hits { scored.entry(idx).or_insert((60, "explicit_repo_binding")); }
            } else if let Some((_, short_repo)) = repo_norm.rsplit_once('/') {
                if let Some(hits) = self.by_repo_exact.get(short_repo) {
                    for &idx in hits { scored.entry(idx).or_insert((50, "explicit_repo_binding")); }
                }
            }
            if !matches!(repo_norm.as_str(), "fdai" | "default" | "prod" | "dev" | "test") {
                if let Some(hits) = self.by_workload_name.get(&repo_norm) {
                    for &idx in hits { scored.entry(idx).or_insert((40, "explicit_name_match")); }
                }
            }
        }
        let mut ranked: Vec<(usize, usize, &'static str)> = scored.into_iter().map(|(i, (s, q))| (i, s, q)).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| self.nodes[a.0].resource_id.cmp(&self.nodes[b.0].resource_id)));
        ranked.into_iter().take(8).map(|(idx, _, q)| (self.nodes[idx], q)).collect()
    }
}

pub(super) fn severity_weight(sev: &str, cvss: Option<f64>, is_kev: bool) -> f64 {
    if is_kev {
        return 1.0;
    }
    if let Some(c) = cvss {
        if c.is_finite() {
            return (c / 10.0).clamp(0.15, 1.0);
        }
    }
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" | "p0" => 0.95,
        "high" | "p1" | "error" => 0.78,
        "medium" | "p2" | "warning" => 0.55,
        "low" | "p3" | "note" => 0.30,
        _ => 0.40,
    }
}

pub(super) fn is_crown_jewel_type(rtype: &str, name: &str) -> bool {
    if is_non_workload_scope_type(rtype, name) {
        return false;
    }
    let low = format!("{} {}", rtype.to_ascii_lowercase(), name.to_ascii_lowercase());
    low.contains("keyvault")
        || low.contains("key-vault")
        || low.contains("key_vault")
        || low.contains("secret-store")
        || low.contains("object-storage")
        || low.contains("storage_account")
        || low.contains("postgres")
        || low.contains("sql")
        || low.contains("cosmos")
        || low.contains("storageaccount")
        || low.contains("microsoft.storage")
        || low.contains("secret")
        || low.contains("database")
        || low.contains("billing")
        || low.contains("prod-db")
}

/// Evaluates a single finding through FDAI's HOT pre-reasoning FoK/ToT, S1->H2 binding,
/// and Subtractive-Only risk gate.
#[must_use]
pub fn evaluate_finding_hot_verdict(
    sig: &SecurityFindingSignal,
    observed_ontology_edges: usize,
    domain_brier_ema: f64,
    h2_seq: u64,
) -> CodeSecurityHotVerdictContract {
    let matched_concepts = usize::from(!sig.rule_id.trim().is_empty())
        + usize::from(sig.code_flow_steps > 0)
        + usize::from(sig.code_or_elf_reachable)
        + usize::from(observed_ontology_edges > 0);
    let expected_edges = 4_usize;
    let observed_edges = usize::from(sig.code_flow_steps > 0)
        + usize::from(sig.smt_verified)
        + usize::from(sig.code_or_elf_reachable)
        + usize::from(observed_ontology_edges > 0);

    let pre = evaluate_pre_reasoning_meta(
        &format!("cs-s1-{}", sig.finding_id),
        matched_concepts,
        4,
        observed_edges,
        expected_edges,
        domain_brier_ema,
        u8::try_from(sig.code_flow_steps.min(5)).unwrap_or(1),
    );

    let verify_pass_rate = if sig.smt_verified && sig.code_or_elf_reachable {
        Some(0.95)
    } else if sig.smt_verified || sig.code_or_elf_reachable {
        Some(0.72)
    } else if sig.code_flow_steps > 0 {
        Some(0.55)
    } else {
        Some(0.32)
    };
    let mut unresolved = usize::from(observed_ontology_edges == 0)
        + usize::from(sig.has_competing_sanitizer_hypothesis)
        + usize::from(sig.causal_verdict.eq_ignore_ascii_case("spurious_confounded"));
    let mut step_depth = sig.code_flow_steps.max(1) + usize::from(observed_ontology_edges > 0);
    let (mut sweeps_executed, mut tot_resweep_corroborated) = (1_u8, false);
    if pre.tot_active {
        sweeps_executed = 2;
        if (!sig.deployed_workloads.is_empty() && observed_ontology_edges > 0)
            || (sig.causal_pn >= 0.80 && !sig.cwe_pillar.is_empty())
            || (sig.smt_verified && sig.code_or_elf_reachable)
        {
            tot_resweep_corroborated = true;
            step_depth = step_depth.saturating_add(1);
            unresolved = unresolved.saturating_sub(1);
        }
    }
    let convergence = compute_recurrent_convergence(step_depth, sig.s1_confidence, verify_pass_rate, unresolved, sig.has_competing_sanitizer_hypothesis);
    let binding = bind_higher_order_thought(&pre, sig.s1_confidence, convergence, DEFAULT_IGNITION_THRESHOLD, domain_brier_ema, h2_seq);
    let base_verdict = match sig.severity.trim().to_ascii_lowercase().as_str() {
        "critical" | "high" | "error" => GateVerdict::Hil,
        _ => GateVerdict::Auto,
    };
    let (_adj_v, adj_contract) = apply_hot_subtractive_risk_gate(base_verdict, sig.s1_confidence, &binding, domain_brier_ema, sig.repeated_unimproved_scans >= 3);
    let mut reasons = binding.reasons.clone();
    for r in &adj_contract.reasons {
        if !reasons.contains(r) { reasons.push(r.clone()); }
    }
    if sig.spoofed_sanitizer_detected { reasons.push(String::from("spoofed_noop_sanitizer_blocked")); }
    if sig.causal_verdict.eq_ignore_ascii_case("spurious_confounded") { reasons.push(String::from("causal_scm_confounder_refuted")); }
    let base_cal = adj_contract.folded_confidence.min(binding.calibrated_confidence);
    let calibrated = if sig.causal_verdict.eq_ignore_ascii_case("spurious_confounded") {
        base_cal.min(0.25)
    } else if sig.lexical_certain_blocked && base_cal > 0.85 {
        0.85
    } else {
        base_cal
    };
    CodeSecurityHotVerdictContract {
        finding_id: sig.finding_id.clone(),
        s1_confidence: binding.s1_claimed_confidence,
        fok_score: binding.fok_score,
        edge_completeness: binding.edge_completeness,
        tot_active: binding.tot_active,
        recommended_sweeps: binding.recommended_sweeps,
        sweeps_executed,
        tot_resweep_corroborated,
        recurrent_convergence: binding.recurrent_convergence,
        awareness_ignited: binding.awareness_ignited,
        live_state_drift_linf: binding.live_state_drift_linf,
        misrepresentation_blocked: binding.misrepresentation_blocked,
        calibrated_confidence: round4(clamp01_finite(calibrated, 0.0)),
        original_verdict: adj_contract.original_verdict,
        adjusted_verdict: adj_contract.adjusted_verdict,
        downgraded: adj_contract.downgraded,
        bipolar_support_damped: round4(clamp01_finite(sig.bipolar_support_damped, 0.0)),
        bipolar_refute_damped: round4(clamp01_finite(sig.bipolar_refute_damped, 0.0)),
        net_bipolar_margin: round4(if sig.net_bipolar_margin.is_finite() { sig.net_bipolar_margin.clamp(-1.0, 1.0) } else { 0.0 }),
        distinct_support_lineages: sig.distinct_support_lineages,
        distinct_refute_lineages: sig.distinct_refute_lineages,
        lexical_certain_blocked: sig.lexical_certain_blocked,
        causal_pn: round4(clamp01_finite(sig.causal_pn, 0.0)),
        causal_ps: round4(clamp01_finite(sig.causal_ps, 0.0)),
        causal_verdict: if sig.causal_verdict.is_empty() { String::from(if sig.smt_verified { "verified_causal" } else { "correlated_unverified" }) } else { sig.causal_verdict.clone() },
        chokepoint_id: sig.chokepoint_id.clone(),
        cwe_pillar: sig.cwe_pillar.clone(),
        unless_prevention_gap: sig.unless_prevention_gap.clone(),
        spoofed_sanitizer_detected: sig.spoofed_sanitizer_detected,
        reasons,
        receipt_digest: binding.receipt_digest,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

/// Discovers multi-hop `Code/Image -> Workload -> Identity -> RBAC -> CrownJewel` attack paths
/// over live ontology nodes and edges using an O(1) inverted anchor index, cycle-free BFS,
/// Pearl 3-valued `unless` inhibition, and Greedy K-Cut counterfactual remediation bundles.
mod graph_and_remediation;
pub use graph_and_remediation::{
    compute_counterfactual_remediation_plan, compute_crown_jewel_blast_radius,
    compute_greedy_k_cut_bundles, diff_hot_attack_paths, discover_chained_attack_paths,
    discover_chained_attack_paths_with_calibration,
};

#[cfg(test)]
mod tests;
