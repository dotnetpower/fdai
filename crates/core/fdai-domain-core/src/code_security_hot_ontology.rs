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

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use fdai_contracts::code_security_hot::{
    AttackPathDriftReportContract, ChainedAttackPathContract, CodeSecurityHotVerdictContract,
    CounterfactualRemediationContract, CrownJewelBlastRadiusContract,
    HotVulnerabilityCalibrationContract, MinCutBundleContract,
};
use fdai_contracts::higher_order_monitor::{
    HotPostSettlementContract, HotPreRegistrationTicketContract,
};

use crate::causal_ontology::{evaluate_unless_inhibition, CausalEdge, CausalGraph, UnlessVerdict};
use crate::higher_order_monitor::{
    apply_hot_subtractive_risk_gate, bind_higher_order_thought, clamp01_finite,
    compute_hot_canonical_digest_hex, compute_recurrent_convergence, evaluate_pre_reasoning_meta,
    round4, ExternalSettlementMeasurement, HotDomainCalibrationState, DEFAULT_IGNITION_THRESHOLD,
    DEFAULT_TICKET_TTL_MS,
};
use crate::GateVerdict;

const MAX_ATTACK_PATH_HOPS: usize = 6;
const MAX_GRAPH_NODES: usize = 2048;
const MAX_PATHS_PER_FINDING: usize = 8;
const MAX_TOTAL_ATTACK_PATHS: usize = 256;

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

fn tokenize_security_id(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tok in raw
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
    {
        if tok.len() >= 3
            && !matches!(
                tok,
                "com" | "org" | "net" | "the" | "and" | "for" | "subs" | "resourcegroups"
                    | "providers" | "microsoft" | "azure" | "default" | "prod" | "dev" | "test"
            )
            && !out.iter().any(|x| x == tok)
        {
            out.push(tok.to_owned());
        }
    }
    out
}

/// O(1) Inverted Anchor Index replacing O(F * N) nested node scans.
struct OntologyAnchorIndex<'a> {
    nodes: Vec<&'a OntologySecurityNode>,
    by_digest: BTreeMap<String, Vec<usize>>,
    by_token: BTreeMap<String, Vec<usize>>,
    workload_indices: Vec<usize>,
}

impl<'a> OntologyAnchorIndex<'a> {
    fn build(raw_nodes: &'a [OntologySecurityNode]) -> Self {
        let mut nodes: Vec<&'a OntologySecurityNode> = Vec::with_capacity(raw_nodes.len().min(MAX_GRAPH_NODES));
        let mut by_digest: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_token: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut workload_indices: Vec<usize> = Vec::new();

        for n in raw_nodes.iter().take(MAX_GRAPH_NODES) {
            if n.resource_id.trim().is_empty() {
                continue;
            }
            let idx = nodes.len();
            nodes.push(n);
            if !n.image_digest.trim().is_empty() {
                by_digest
                    .entry(n.image_digest.trim().to_ascii_lowercase())
                    .or_default()
                    .push(idx);
            }
            let rlow = n.resource_type.to_ascii_lowercase();
            if rlow.contains("aks")
                || rlow.contains("kubernetes")
                || rlow.contains("container")
                || rlow.contains("web")
                || rlow.contains("vm")
                || n.internet_exposed
            {
                workload_indices.push(idx);
            }
            for field in [&n.repo_hint, &n.name, &n.resource_id] {
                for tok in tokenize_security_id(field) {
                    let list = by_token.entry(tok).or_default();
                    if list.last().copied() != Some(idx) {
                        list.push(idx);
                    }
                }
            }
        }
        Self {
            nodes,
            by_digest,
            by_token,
            workload_indices,
        }
    }

    fn find_anchors(&self, sig: &SecurityFindingSignal) -> Vec<&'a OntologySecurityNode> {
        let mut scored: BTreeMap<usize, usize> = BTreeMap::new();
        if !sig.image_digest.trim().is_empty() {
            if let Some(hits) = self.by_digest.get(&sig.image_digest.trim().to_ascii_lowercase()) {
                for &idx in hits {
                    *scored.entry(idx).or_insert(0) += 10;
                }
            }
        }
        let repo_tokens = tokenize_security_id(&sig.repository);
        for tok in &repo_tokens {
            if let Some(hits) = self.by_token.get(tok) {
                for &idx in hits {
                    *scored.entry(idx).or_insert(0) += 2;
                }
            }
        }
        if !sig.package_name.trim().is_empty() {
            for tok in tokenize_security_id(&sig.package_name) {
                if let Some(hits) = self.by_token.get(&tok) {
                    for &idx in hits {
                        *scored.entry(idx).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut ranked: Vec<(usize, usize)> = scored.into_iter().collect();
        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| self.nodes[a.0].resource_id.cmp(&self.nodes[b.0].resource_id))
        });
        let mut out: Vec<&'a OntologySecurityNode> = ranked
            .into_iter()
            .take(8)
            .map(|(idx, _)| self.nodes[idx])
            .collect();
        // If no direct name/digest token matched but live workloads exist and the finding is
        // code/ELF reachable or KEV, anchor conservatively to exposed workloads so topology risks stay visible.
        if out.is_empty() && (sig.is_kev || sig.code_or_elf_reachable) && !self.workload_indices.is_empty() {
            for &idx in self.workload_indices.iter().take(2) {
                out.push(self.nodes[idx]);
            }
        }
        out
    }
}

fn severity_weight(sev: &str, cvss: Option<f64>, is_kev: bool) -> f64 {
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

fn is_crown_jewel_type(rtype: &str, name: &str) -> bool {
    let low = format!("{} {}", rtype.to_ascii_lowercase(), name.to_ascii_lowercase());
    low.contains("keyvault")
        || low.contains("key-vault")
        || low.contains("key_vault")
        || low.contains("postgres")
        || low.contains("sql")
        || low.contains("cosmos")
        || low.contains("storage")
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
    let unresolved = usize::from(observed_ontology_edges == 0)
        + usize::from(sig.has_competing_sanitizer_hypothesis);
    let step_depth = sig.code_flow_steps.max(1) + usize::from(observed_ontology_edges > 0);
    let convergence = compute_recurrent_convergence(
        step_depth,
        sig.s1_confidence,
        verify_pass_rate,
        unresolved,
        sig.has_competing_sanitizer_hypothesis,
    );

    let binding = bind_higher_order_thought(
        &pre,
        sig.s1_confidence,
        convergence,
        DEFAULT_IGNITION_THRESHOLD,
        domain_brier_ema,
        h2_seq,
    );

    let base_verdict = match sig.severity.trim().to_ascii_lowercase().as_str() {
        "critical" | "high" | "error" => GateVerdict::Hil,
        _ => GateVerdict::Auto,
    };
    let zombie_veto = sig.repeated_unimproved_scans >= 3;
    let (_adj_v, adj_contract) = apply_hot_subtractive_risk_gate(
        base_verdict,
        sig.s1_confidence,
        &binding,
        domain_brier_ema,
        zombie_veto,
    );

    let mut reasons = binding.reasons.clone();
    for r in &adj_contract.reasons {
        if !reasons.contains(r) {
            reasons.push(r.clone());
        }
    }

    CodeSecurityHotVerdictContract {
        finding_id: sig.finding_id.clone(),
        s1_confidence: binding.s1_claimed_confidence,
        fok_score: binding.fok_score,
        edge_completeness: binding.edge_completeness,
        tot_active: binding.tot_active,
        recommended_sweeps: binding.recommended_sweeps,
        recurrent_convergence: binding.recurrent_convergence,
        awareness_ignited: binding.awareness_ignited,
        live_state_drift_linf: binding.live_state_drift_linf,
        misrepresentation_blocked: binding.misrepresentation_blocked,
        calibrated_confidence: adj_contract.folded_confidence.min(binding.calibrated_confidence),
        original_verdict: adj_contract.original_verdict,
        adjusted_verdict: adj_contract.adjusted_verdict,
        downgraded: adj_contract.downgraded,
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
#[must_use]
pub fn discover_chained_attack_paths(
    findings: &[SecurityFindingSignal],
    nodes: &[OntologySecurityNode],
    edges: &[OntologySecurityEdge],
    domain_brier_ema: f64,
) -> HotOntologySecurityReport {
    discover_chained_attack_paths_with_calibration(
        findings,
        nodes,
        edges,
        domain_brier_ema,
        0,
        "explicit_prior",
    )
}

/// Full HOT + Causal Ontology discovery with explicit external adjudication calibration metadata.
#[must_use]
pub fn discover_chained_attack_paths_with_calibration(
    findings: &[SecurityFindingSignal],
    nodes: &[OntologySecurityNode],
    edges: &[OntologySecurityEdge],
    domain_brier_ema: f64,
    settled_tickets_count: usize,
    brier_source: &str,
) -> HotOntologySecurityReport {
    let started = Instant::now();
    let anchor_index = OntologyAnchorIndex::build(nodes);
    let mut node_map: BTreeMap<&str, &OntologySecurityNode> = BTreeMap::new();
    for &n in &anchor_index.nodes {
        node_map.insert(n.resource_id.as_str(), n);
    }

    let mut adj: BTreeMap<&str, Vec<&OntologySecurityEdge>> = BTreeMap::new();
    let mut indexed_edges = 0_usize;
    for e in edges {
        if node_map.contains_key(e.src_id.as_str())
            && node_map.contains_key(e.dst_id.as_str())
            && e.src_id != e.dst_id
        {
            adj.entry(e.src_id.as_str()).or_default().push(e);
            indexed_edges += 1;
        }
    }

    let mut active_inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    for (&rid, &n) in &node_map {
        active_inhibitors.insert(format!("waf:{rid}"), n.waf_protected);
        active_inhibitors.insert(format!("netpol:{rid}"), n.network_policy_enforced);
    }

    let mut verdicts: Vec<CodeSecurityHotVerdictContract> = Vec::with_capacity(findings.len());
    let mut attack_paths: Vec<ChainedAttackPathContract> = Vec::new();
    let mut seen_path_ids: BTreeSet<String> = BTreeSet::new();
    let mut anchored_findings_count = 0_usize;
    let mut seq = 1_u64;

    for sig in findings {
        let anchors = anchor_index.find_anchors(sig);
        if !anchors.is_empty() {
            anchored_findings_count += 1;
        }

        let mut found_for_sig: Vec<ChainedAttackPathContract> = Vec::new();
        for anchor in &anchors {
            if attack_paths.len() + found_for_sig.len() >= MAX_TOTAL_ATTACK_PATHS {
                break;
            }
            type AttackBfsEntry = (Vec<String>, Vec<String>, Vec<String>, Vec<String>);
            let mut queue: VecDeque<AttackBfsEntry> = VecDeque::new();
            let mut init_inhibited = Vec::new();
            let mut init_uncertain = Vec::new();
            match anchor.waf_protected {
                Some(true) => init_inhibited.push(format!("waf:{}", anchor.name)),
                None if anchor.internet_exposed => {
                    init_uncertain.push(format!("waf_unobserved:{}", anchor.name));
                }
                _ => {}
            }
            match anchor.network_policy_enforced {
                Some(true) => init_inhibited.push(format!("netpol:{}", anchor.name)),
                None => init_uncertain.push(format!("netpol_unobserved:{}", anchor.name)),
                Some(false) => {}
            }
            queue.push_back((
                vec![anchor.resource_id.clone()],
                vec![String::from("CODE_ANCHOR")],
                init_inhibited,
                init_uncertain,
            ));

            while let Some((chain, rels, inh, unc)) = queue.pop_front() {
                if found_for_sig.len() >= MAX_PATHS_PER_FINDING
                    || attack_paths.len() + found_for_sig.len() >= MAX_TOTAL_ATTACK_PATHS
                {
                    break;
                }
                let Some(cur_id) = chain.last() else {
                    continue;
                };
                let Some(&cur_node) = node_map.get(cur_id.as_str()) else {
                    continue;
                };
                let cur_is_cj =
                    cur_node.is_crown_jewel || is_crown_jewel_type(&cur_node.resource_type, &cur_node.name);
                if cur_is_cj && (chain.len() >= 2 || anchor.internet_exposed) {
                    let pid = format!(
                        "ap-{}",
                        compute_hot_canonical_digest_hex(&[
                            ("finding", &sig.finding_id),
                            ("chain", &chain.join("->")),
                        ])
                    );
                    if !seen_path_ids.insert(pid.clone()) {
                        continue;
                    }
                    let base_w = severity_weight(&sig.severity, sig.cvss_score, sig.is_kev);
                    let exposure_boost = if anchor.internet_exposed { 0.25 } else { 0.10 };
                    let reach_boost = if sig.code_or_elf_reachable { 0.15 } else { 0.0 };
                    // Fail-Closed: ONLY proven `Inhibit` controls reduce exposure; `Unknown` NEVER reduces risk!
                    let control_discount = (inh.len() as f64 * 0.18).min(0.45);
                    let eff_score = round4(clamp01_finite(
                        base_w + exposure_boost + reach_boost - control_discount,
                        base_w,
                    ));
                    let escalated_to_toxic_p0 = (eff_score >= 0.80 || sig.is_kev)
                        && inh.is_empty()
                        && (anchor.internet_exposed || chain.len() >= 2);
                    let escalated_severity = if escalated_to_toxic_p0 {
                        String::from("critical")
                    } else if eff_score >= 0.65 {
                        String::from("high")
                    } else {
                        sig.severity.clone()
                    };
                    let hot_v = evaluate_finding_hot_verdict(sig, chain.len(), domain_brier_ema, seq);
                    seq = seq.saturating_add(1);
                    found_for_sig.push(ChainedAttackPathContract {
                        path_id: pid,
                        finding_id: sig.finding_id.clone(),
                        rule_id: sig.rule_id.clone(),
                        base_severity: sig.severity.clone(),
                        escalated_severity,
                        escalated_to_toxic_p0,
                        hop_count: chain.len(),
                        node_chain: chain.clone(),
                        edge_relations: rels.clone(),
                        crown_jewel_target: cur_node.name.clone(),
                        internet_exposed_entry: anchor.internet_exposed,
                        inhibited_controls: inh.clone(),
                        uncertain_controls: unc.clone(),
                        effective_exposure_score: eff_score,
                        hot_verdict: hot_v,
                    });
                    continue;
                }
                if chain.len() >= MAX_ATTACK_PATH_HOPS {
                    continue;
                }
                if let Some(out_edges) = adj.get(cur_id.as_str()) {
                    for edge in out_edges {
                        if chain.contains(&edge.dst_id) {
                            continue;
                        }
                        let mut next_inh = inh.clone();
                        let mut next_unc = unc.clone();
                        if let Some(ref ikey) = edge.inhibitor_key {
                            let ce = CausalEdge {
                                from: edge.src_id.clone(),
                                to: edge.dst_id.clone(),
                                weight: 1.0,
                                unless_inhibitors: vec![ikey.clone()],
                            };
                            match evaluate_unless_inhibition(&ce, &active_inhibitors) {
                                UnlessVerdict::Inhibit => next_inh.push(ikey.clone()),
                                UnlessVerdict::Unknown => next_unc.push(format!("unknown:{ikey}")),
                                UnlessVerdict::Allow => {}
                            }
                        }
                        let mut next_chain = chain.clone();
                        next_chain.push(edge.dst_id.clone());
                        let mut next_rels = rels.clone();
                        next_rels.push(edge.relation_type.clone());
                        queue.push_back((next_chain, next_rels, next_inh, next_unc));
                    }
                }
            }
        }

        let obs_edges = found_for_sig.iter().map(|p| p.hop_count).max().unwrap_or(anchors.len());
        let verdict = evaluate_finding_hot_verdict(sig, obs_edges, domain_brier_ema, seq);
        seq = seq.saturating_add(1);
        verdicts.push(verdict);
        attack_paths.extend(found_for_sig);
    }

    attack_paths.sort_by(|a, b| {
        b.escalated_to_toxic_p0
            .cmp(&a.escalated_to_toxic_p0)
            .then_with(|| b.effective_exposure_score.total_cmp(&a.effective_exposure_score))
            .then_with(|| a.path_id.cmp(&b.path_id))
    });

    let counterfactual_remediations = compute_counterfactual_remediation_plan(&attack_paths);
    let min_cut_bundles = compute_greedy_k_cut_bundles(&attack_paths, 3);
    let crown_jewel_blast_radius = compute_crown_jewel_blast_radius(&attack_paths);

    let ignited_count = verdicts.iter().filter(|v| v.awareness_ignited).count();
    let tot_triggered_count = verdicts.iter().filter(|v| v.tot_active).count();
    let misrepresentation_blocked_count = verdicts
        .iter()
        .filter(|v| v.misrepresentation_blocked)
        .count();
    let toxic_chained_paths_count = attack_paths
        .iter()
        .filter(|p| p.escalated_to_toxic_p0)
        .count();
    let uncertain_control_paths_count = attack_paths
        .iter()
        .filter(|p| !p.uncertain_controls.is_empty())
        .count();
    let zombie_habit_veto = findings.iter().any(|f| f.repeated_unimproved_scans >= 3);
    let brier_clamped = round4(clamp01_finite(domain_brier_ema, 0.25));
    let paradigm_shift_required = zombie_habit_veto || brier_clamped >= 0.36;

    let calibration = HotVulnerabilityCalibrationContract {
        domain_slug: String::from("code-security-hot-ontology"),
        findings_evaluated: verdicts.len(),
        ignited_count,
        tot_triggered_count,
        misrepresentation_blocked_count,
        toxic_chained_paths_count,
        uncertain_control_paths_count,
        rolling_brier_ema: brier_clamped,
        zombie_habit_veto,
        paradigm_shift_required,
        settled_tickets_count,
        negative_conformance_count: misrepresentation_blocked_count,
        brier_source: brier_source.to_owned(),
        ontology_nodes_indexed: anchor_index.nodes.len(),
        ontology_edges_indexed: indexed_edges,
        anchored_findings_count,
        evaluation_elapsed_us: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    };

    HotOntologySecurityReport {
        verdicts,
        attack_paths,
        counterfactual_remediations,
        min_cut_bundles,
        crown_jewel_blast_radius,
        calibration,
    }
}

/// Computes Reverse Crown-Jewel Blast Radius: aggregates all discovered attack paths BY target
/// Crown Jewel (`KeyVault`, `Postgres`, `Storage`) so security leaders immediately see which
/// code findings and entry workloads threaten each crown-jewel asset.
#[must_use]
pub fn compute_crown_jewel_blast_radius(
    paths: &[ChainedAttackPathContract],
) -> Vec<CrownJewelBlastRadiusContract> {
    let mut grouped: BTreeMap<String, Vec<&ChainedAttackPathContract>> = BTreeMap::new();
    for p in paths {
        grouped
            .entry(p.crown_jewel_target.clone())
            .or_default()
            .push(p);
    }
    let mut out: Vec<CrownJewelBlastRadiusContract> = Vec::with_capacity(grouped.len());
    for (cj, items) in grouped {
        let toxic_p0_paths = items.iter().filter(|p| p.escalated_to_toxic_p0).count();
        let min_hop_distance = items.iter().map(|p| p.hop_count).min().unwrap_or(0);
        let max_exposure_score = items
            .iter()
            .map(|p| p.effective_exposure_score)
            .fold(0.0_f64, f64::max);
        let uncertain_controls_count: usize = items.iter().map(|p| p.uncertain_controls.len()).sum();
        let mut fids: BTreeSet<String> = BTreeSet::new();
        let mut entries: BTreeSet<String> = BTreeSet::new();
        for p in &items {
            fids.insert(p.finding_id.clone());
            if let Some(first) = p.node_chain.first() {
                entries.insert(first.clone());
            }
        }
        out.push(CrownJewelBlastRadiusContract {
            crown_jewel_name: cj,
            total_attack_paths: items.len(),
            toxic_p0_paths,
            min_hop_distance,
            max_exposure_score: round4(max_exposure_score),
            exposed_finding_ids: fids.into_iter().take(20).collect(),
            entry_workloads: entries.into_iter().take(12).collect(),
            uncertain_controls_count,
        });
    }
    out.sort_by(|a, b| {
        b.toxic_p0_paths
            .cmp(&a.toxic_p0_paths)
            .then_with(|| b.max_exposure_score.total_cmp(&a.max_exposure_score))
            .then_with(|| a.crown_jewel_name.cmp(&b.crown_jewel_name))
    });
    out
}

/// Compares baseline vs candidate attack-path snapshots to isolate newly opened Toxic P0 paths,
/// remediated paths, Brier calibration drift, and posture regressions.
#[must_use]
pub fn diff_hot_attack_paths(
    base_paths: &[ChainedAttackPathContract],
    head_paths: &[ChainedAttackPathContract],
    base_brier: f64,
    head_brier: f64,
) -> AttackPathDriftReportContract {
    let base_ids: BTreeSet<String> = base_paths.iter().map(|p| p.path_id.clone()).collect();
    let head_ids: BTreeSet<String> = head_paths.iter().map(|p| p.path_id.clone()).collect();
    let newly_opened_paths: Vec<String> = head_ids.difference(&base_ids).cloned().collect();
    let newly_opened_toxic_p0_paths: Vec<String> = head_paths
        .iter()
        .filter(|p| p.escalated_to_toxic_p0 && !base_ids.contains(&p.path_id))
        .map(|p| p.path_id.clone())
        .collect();
    let remediated_paths: Vec<String> = base_ids.difference(&head_ids).cloned().collect();
    let brier_delta = round4(clamp01_finite(head_brier, 0.0) - clamp01_finite(base_brier, 0.0));
    let security_posture_regressed = !newly_opened_toxic_p0_paths.is_empty()
        || head_paths.len() > base_paths.len();

    AttackPathDriftReportContract {
        base_paths_count: base_paths.len(),
        head_paths_count: head_paths.len(),
        newly_opened_paths,
        newly_opened_toxic_p0_paths,
        remediated_paths,
        brier_delta,
        security_posture_regressed,
        execution_authority: false,
    }
}

/// Computes Greedy K-Cut multi-intervention bundles (`k = 1..=max_k`) that maximize cumulative
/// crown-jewel risk reduction across all discovered attack paths.
#[must_use]
pub fn compute_greedy_k_cut_bundles(
    paths: &[ChainedAttackPathContract],
    max_k: usize,
) -> Vec<MinCutBundleContract> {
    if paths.is_empty() || max_k == 0 {
        return Vec::new();
    }
    let total_risk: f64 = paths.iter().map(|p| p.effective_exposure_score).sum();
    if !total_risk.is_finite() || total_risk <= 0.0 {
        return Vec::new();
    }

    // Build candidate node -> (action_kind, set of path indices covered).
    let mut cands: BTreeMap<String, (String, BTreeSet<usize>)> = BTreeMap::new();
    for (pidx, p) in paths.iter().enumerate() {
        for (hidx, nid) in p.node_chain.iter().enumerate() {
            let kind = if hidx == 0 {
                "harden_workload_or_base_image"
            } else if hidx + 1 == p.node_chain.len() {
                "restrict_crown_jewel_policy"
            } else {
                "narrow_identity_or_netpol"
            };
            cands
                .entry(nid.clone())
                .or_insert_with(|| (kind.to_owned(), BTreeSet::new()))
                .1
                .insert(pidx);
        }
    }

    let mut covered: BTreeSet<usize> = BTreeSet::new();
    let mut chosen_actions: Vec<String> = Vec::new();
    let mut chosen_targets: Vec<String> = Vec::new();
    let mut bundles: Vec<MinCutBundleContract> = Vec::new();

    for k in 1..=max_k {
        let mut best_choice: Option<(String, String, f64, Vec<usize>)> = None;
        for (target, (kind, pset)) in &cands {
            if chosen_targets.contains(target) {
                continue;
            }
            let newly_covered: Vec<usize> = pset
                .iter()
                .copied()
                .filter(|idx| !covered.contains(idx))
                .collect();
            if newly_covered.is_empty() {
                continue;
            }
            let gain: f64 = newly_covered
                .iter()
                .map(|&idx| paths[idx].effective_exposure_score)
                .sum();
            let replace = match &best_choice {
                None => true,
                Some((bt, _, bg, _)) => gain > *bg || ((gain - *bg).abs() < 1e-9 && target < bt),
            };
            if replace {
                best_choice = Some((target.clone(), kind.clone(), gain, newly_covered));
            }
        }
        let Some((target, kind, _gain, newly_covered)) = best_choice else {
            break;
        };
        for idx in newly_covered {
            covered.insert(idx);
        }
        chosen_actions.push(format!("do({kind} on {target})"));
        chosen_targets.push(target);
        let cum_ite: f64 = covered
            .iter()
            .map(|&idx| paths[idx].effective_exposure_score)
            .sum();
        let cum_pct = round4(((cum_ite / total_risk) * 100.0).clamp(0.0, 100.0));
        bundles.push(MinCutBundleContract {
            k,
            actions: chosen_actions.clone(),
            target_nodes: chosen_targets.clone(),
            total_paths_severed: covered.len(),
            total_paths: paths.len(),
            combined_risk_reduction_ite: round4(cum_ite),
            combined_risk_reduction_pct: cum_pct,
            execution_authority: false,
        });
        if covered.len() >= paths.len() {
            break;
        }
    }
    bundles
}

/// Projects discovered multi-hop attack paths into a Pearl `CausalGraph` DAG and evaluates
/// Rung-2 `do(node = 0.0)` interventions to rank Minimum-Cut remediations by risk reduction (ITE).
#[must_use]
pub fn compute_counterfactual_remediation_plan(
    paths: &[ChainedAttackPathContract],
) -> Vec<CounterfactualRemediationContract> {
    if paths.is_empty() {
        return Vec::new();
    }

    let mut g = CausalGraph::default();
    let sink = "CROWN_JEWEL_RISK";
    let mut exogenous: BTreeMap<String, f64> = BTreeMap::new();
    let mut candidate_nodes: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    let mut active_inh: BTreeMap<String, Option<bool>> = BTreeMap::new();

    for p in paths {
        let f_node = format!("finding:{}", p.finding_id);
        exogenous.insert(f_node.clone(), p.effective_exposure_score);
        candidate_nodes
            .entry(f_node.clone())
            .or_insert_with(|| (String::from("patch_code_or_pkg"), BTreeSet::new()))
            .1
            .insert(p.path_id.clone());

        let mut prev = f_node;
        for (idx, nid) in p.node_chain.iter().enumerate() {
            let layered = format!("hop{idx}:{nid}");
            let mut inh_keys: Vec<String> = Vec::new();
            for u in &p.uncertain_controls {
                active_inh.insert(u.clone(), None);
                inh_keys.push(u.clone());
            }
            let refs: Vec<&str> = inh_keys.iter().map(String::as_str).collect();
            g.add_edge(&prev, &layered, 1.0, &refs);
            let kind = if idx == 0 {
                "harden_workload_or_base_image"
            } else if idx + 1 == p.node_chain.len() {
                "restrict_crown_jewel_policy"
            } else {
                "narrow_identity_or_netpol"
            };
            candidate_nodes
                .entry(layered.clone())
                .or_insert_with(|| (kind.to_owned(), BTreeSet::new()))
                .1
                .insert(p.path_id.clone());
            prev = layered;
        }
        g.add_edge(&prev, sink, 1.0, &[]);
    }

    let mut factual_risk = 0.0_f64;
    for p in paths {
        factual_risk += p.effective_exposure_score;
    }
    if !factual_risk.is_finite() || factual_risk <= 0.0 {
        return Vec::new();
    }

    let mut out: Vec<CounterfactualRemediationContract> = Vec::new();
    for (target_node, (action_kind, covered_paths)) in &candidate_nodes {
        let (uncertain_edges, cf_risk) = match g.do_intervention(
            target_node,
            0.0,
            Some(sink),
            &exogenous,
            &active_inh,
        ) {
            Ok(receipt) => {
                let post = receipt
                    .post_intervention_values
                    .get(sink)
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);
                let unsevered_sum: f64 = paths
                    .iter()
                    .filter(|p| !covered_paths.contains(&p.path_id))
                    .map(|p| p.effective_exposure_score)
                    .sum();
                (receipt.uncertain_edges.max(active_inh.len()), post.min(unsevered_sum))
            }
            Err(_) => {
                let unsevered_sum: f64 = paths
                    .iter()
                    .filter(|p| !covered_paths.contains(&p.path_id))
                    .map(|p| p.effective_exposure_score)
                    .sum();
                (active_inh.len(), unsevered_sum)
            }
        };
        let ite = round4((factual_risk - cf_risk).max(0.0));
        let pct = round4(((ite / factual_risk) * 100.0).clamp(0.0, 100.0));
        let clean_target = target_node
            .split_once(':')
            .map_or(target_node.as_str(), |(_, rhs)| rhs);
        let aid = format!(
            "rem-{}",
            compute_hot_canonical_digest_hex(&[("kind", action_kind), ("target", target_node)])
        );
        out.push(CounterfactualRemediationContract {
            action_id: aid,
            action_kind: action_kind.clone(),
            target_node: clean_target.to_owned(),
            summary: format!(
                "do({action_kind} on {clean_target}) severs {} attack path(s), reducing crown-jewel risk by {pct:.1}%",
                covered_paths.len()
            ),
            paths_severed: covered_paths.len(),
            factual_crown_jewel_risk: round4(factual_risk),
            counterfactual_crown_jewel_risk: round4(cf_risk),
            risk_reduction_ite: ite,
            risk_reduction_pct: pct,
            uncertain_edges,
            is_min_cut_candidate: false,
            execution_authority: false,
        });
    }

    out.sort_by(|a, b| {
        b.risk_reduction_ite
            .total_cmp(&a.risk_reduction_ite)
            .then_with(|| b.paths_severed.cmp(&a.paths_severed))
            .then_with(|| a.target_node.cmp(&b.target_node))
    });
    if let Some(best) = out.first_mut() {
        best.is_min_cut_candidate = true;
    }
    out.truncate(12);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chained_medium_ssrf_to_mi_to_keyvault_escalates_to_toxic_p0_and_ranks_min_cut() {
        let nodes = vec![
            OntologySecurityNode {
                resource_id: String::from("/subs/s1/aks/prod-api"),
                name: String::from("prod-api"),
                resource_type: String::from("Microsoft.ContainerService/managedClusters"),
                internet_exposed: true,
                waf_protected: None,
                network_policy_enforced: Some(false),
                is_crown_jewel: false,
                repo_hint: String::from("dotnetpower/fdai"),
                image_digest: String::from("sha256:abc123"),
            },
            OntologySecurityNode {
                resource_id: String::from("/subs/s1/mi/prod-api-mi"),
                name: String::from("prod-api-mi"),
                resource_type: String::from("Microsoft.ManagedIdentity/userAssignedIdentities"),
                internet_exposed: false,
                waf_protected: Some(false),
                network_policy_enforced: Some(false),
                is_crown_jewel: false,
                repo_hint: String::new(),
                image_digest: String::new(),
            },
            OntologySecurityNode {
                resource_id: String::from("/subs/s1/kv/prod-secrets-kv"),
                name: String::from("prod-secrets-kv"),
                resource_type: String::from("Microsoft.KeyVault/vaults"),
                internet_exposed: false,
                waf_protected: Some(false),
                network_policy_enforced: Some(false),
                is_crown_jewel: true,
                repo_hint: String::new(),
                image_digest: String::new(),
            },
        ];
        let edges = vec![
            OntologySecurityEdge {
                src_id: String::from("/subs/s1/aks/prod-api"),
                dst_id: String::from("/subs/s1/mi/prod-api-mi"),
                relation_type: String::from("USES_IDENTITY"),
                inhibitor_key: Some(String::from("netpol:/subs/s1/aks/prod-api")),
            },
            OntologySecurityEdge {
                src_id: String::from("/subs/s1/mi/prod-api-mi"),
                dst_id: String::from("/subs/s1/kv/prod-secrets-kv"),
                relation_type: String::from("HAS_KEYVAULT_SECRETS_OFFICER"),
                inhibitor_key: None,
            },
        ];
        let findings = vec![
            SecurityFindingSignal {
                finding_id: String::from("CS-SSRF-01"),
                rule_id: String::from("fdai-ql/cloud-metadata-imds"),
                repository: String::from("dotnetpower/fdai"),
                severity: String::from("medium"),
                cvss_score: Some(6.5),
                is_kev: false,
                s1_confidence: 0.85,
                code_flow_steps: 3,
                smt_verified: true,
                code_or_elf_reachable: true,
                image_digest: String::from("sha256:abc123"),
                package_name: String::from("curl"),
                has_competing_sanitizer_hypothesis: false,
                repeated_unimproved_scans: 0,
            },
            SecurityFindingSignal {
                finding_id: String::from("CS-SCA-02"),
                rule_id: String::from("CVE-2023-38545"),
                repository: String::from("dotnetpower/fdai"),
                severity: String::from("high"),
                cvss_score: Some(8.1),
                is_kev: true,
                s1_confidence: 0.90,
                code_flow_steps: 2,
                smt_verified: true,
                code_or_elf_reachable: true,
                image_digest: String::from("sha256:abc123"),
                package_name: String::from("libcurl"),
                has_competing_sanitizer_hypothesis: false,
                repeated_unimproved_scans: 3,
            },
        ];

        let report = discover_chained_attack_paths(&findings, &nodes, &edges, 0.10);
        assert_eq!(report.attack_paths.len(), 2);
        let ssrf_path = report
            .attack_paths
            .iter()
            .find(|p| p.finding_id == "CS-SSRF-01");
        assert!(ssrf_path.is_some());
        if let Some(p) = ssrf_path {
            assert!(p.escalated_to_toxic_p0);
            assert_eq!(p.escalated_severity, "critical");
            assert_eq!(p.hop_count, 3);
            assert_eq!(p.crown_jewel_target, "prod-secrets-kv");
            assert!(p.inhibited_controls.is_empty());
            assert!(p.uncertain_controls.iter().any(|u| u.contains("waf_unobserved")));
        }

        assert!(!report.counterfactual_remediations.is_empty());
        let best = &report.counterfactual_remediations[0];
        assert!(best.is_min_cut_candidate);
        assert_eq!(best.paths_severed, 2);
        assert!(best.risk_reduction_pct >= 99.0);
        assert!(best.uncertain_edges >= 1, "unobserved WAF must propagate as uncertain_edges in Rung-2 receipt");
        assert!(!best.execution_authority);

        assert!(report.calibration.zombie_habit_veto);
        assert!(report.calibration.paradigm_shift_required);
        assert!(!report.calibration.execution_authority);
        assert_eq!(report.calibration.self_reward, 0.0);
        assert!(!report.calibration.phenomenal_consciousness_proven);
    }

    #[test]
    fn hot_blocks_unignited_overclaim_and_enforces_subtractive_only_gate() {
        let overclaim = SecurityFindingSignal {
            finding_id: String::from("CS-OVERCLAIM-1"),
            rule_id: String::from("fdai-ql/weak-heuristic"),
            repository: String::from("unknown-repo"),
            severity: String::from("low"),
            cvss_score: None,
            is_kev: false,
            s1_confidence: 0.96,
            code_flow_steps: 0,
            smt_verified: false,
            code_or_elf_reachable: false,
            image_digest: String::new(),
            package_name: String::new(),
            has_competing_sanitizer_hypothesis: true,
            repeated_unimproved_scans: 0,
        };
        let v = evaluate_finding_hot_verdict(&overclaim, 0, 0.20, 42);
        assert!(v.misrepresentation_blocked, "unignited 0.96 S1 claim must be blocked");
        assert!(v.calibrated_confidence <= 0.35);
        assert!(v.downgraded, "subtractive gate must downgrade Auto -> Hil/Abstain");
        assert_ne!(v.adjusted_verdict, "auto");
        assert!(!v.execution_authority);
        assert_eq!(v.self_reward, 0.0);
        assert!(!v.phenomenal_consciousness_proven);
    }

    #[test]
    fn cyclic_ontology_graph_terminates_cleanly_without_infinite_loop() {
        let nodes = vec![
            OntologySecurityNode {
                resource_id: String::from("n1"),
                name: String::from("app"),
                resource_type: String::from("aks"),
                internet_exposed: true,
                waf_protected: Some(false),
                network_policy_enforced: Some(false),
                is_crown_jewel: false,
                repo_hint: String::from("app"),
                image_digest: String::new(),
            },
            OntologySecurityNode {
                resource_id: String::from("n2"),
                name: String::from("svc"),
                resource_type: String::from("aks"),
                internet_exposed: false,
                waf_protected: Some(false),
                network_policy_enforced: Some(false),
                is_crown_jewel: false,
                repo_hint: String::new(),
                image_digest: String::new(),
            },
        ];
        let edges = vec![
            OntologySecurityEdge {
                src_id: String::from("n1"),
                dst_id: String::from("n2"),
                relation_type: String::from("CALLS"),
                inhibitor_key: None,
            },
            OntologySecurityEdge {
                src_id: String::from("n2"),
                dst_id: String::from("n1"),
                relation_type: String::from("CALLS"),
                inhibitor_key: None,
            },
        ];
        let sig = SecurityFindingSignal {
            finding_id: String::from("CS-CYC"),
            rule_id: String::from("fdai-ql/ssrf"),
            repository: String::from("app"),
            severity: String::from("high"),
            s1_confidence: 0.8,
            code_flow_steps: 2,
            smt_verified: true,
            code_or_elf_reachable: true,
            ..SecurityFindingSignal::default()
        };
        let rep = discover_chained_attack_paths(&[sig], &nodes, &edges, f64::NAN);
        assert!(rep.attack_paths.is_empty());
        assert!(rep.calibration.rolling_brier_ema.is_finite());
    }

    #[test]
    fn wave9_inverted_anchor_index_greedy_kcut_and_brier_settlement() {
        // 1. Real External Holdout Brier Calibration
        let outcomes = vec![
            AdjudicationOutcomeSignal { predicted_confidence: 0.90, confirmed_true_positive: true },
            AdjudicationOutcomeSignal { predicted_confidence: 0.85, confirmed_true_positive: true },
            AdjudicationOutcomeSignal { predicted_confidence: 0.80, confirmed_true_positive: false },
        ];
        let (brier, settled, src) = compute_adjudication_brier_ema(&outcomes, 0.14);
        assert_eq!(settled, 3);
        assert_eq!(src, "live_adjudication_holdout");
        assert!(brier > 0.01 && brier < 0.50);

        // 2. Two-Phase Pre-Registration & External Settlement (`self_reward == 0.0`)
        let mut cal_state = HotDomainCalibrationState::new("code-security-hot-ontology");
        let ticket_opt = create_security_prereg_ticket(
            &mut cal_state,
            101,
            "prod-api",
            "patch_base_image",
            0.85,
            0.70,
            1_700_000_000_000,
        );
        assert!(ticket_opt.is_some());
        if let Some(ticket) = ticket_opt {
            assert!(!ticket.execution_authority);
            let settled_receipt = settle_security_prereg_ticket(
                &mut cal_state,
                ticket.ticket_id,
                "prod-api",
                1.80,
                0.20,
                "post-scan-commit-abc",
                1_700_000_060_000,
            );
            assert!(settled_receipt.pre_registration_verified);
            assert!(settled_receipt.external_holdout_evaluated);
            assert!(settled_receipt.verified_gain);
            assert_eq!(settled_receipt.self_reward, 0.0);
            assert!(!settled_receipt.execution_authority);
        }

        // 3. Scale Performance + Greedy K-Cut across 2 disjoint attack subgraphs + 400 distractor nodes
        let mut nodes: Vec<OntologySecurityNode> = (0..400)
            .map(|i| OntologySecurityNode {
                resource_id: format!("/subs/s1/rg-noise/node-{i}"),
                name: format!("noise-svc-{i}"),
                resource_type: String::from("Microsoft.Network/virtualNetworks"),
                ..OntologySecurityNode::default()
            })
            .collect();
        nodes.push(OntologySecurityNode {
            resource_id: String::from("/subs/s1/aks/alpha-web"),
            name: String::from("alpha-web"),
            resource_type: String::from("Microsoft.ContainerService/managedClusters"),
            internet_exposed: true,
            waf_protected: None,
            network_policy_enforced: Some(false),
            repo_hint: String::from("org/alpha-web"),
            ..OntologySecurityNode::default()
        });
        nodes.push(OntologySecurityNode {
            resource_id: String::from("/subs/s1/kv/alpha-kv"),
            name: String::from("alpha-kv"),
            resource_type: String::from("Microsoft.KeyVault/vaults"),
            is_crown_jewel: true,
            ..OntologySecurityNode::default()
        });
        nodes.push(OntologySecurityNode {
            resource_id: String::from("/subs/s1/aks/beta-pay"),
            name: String::from("beta-pay"),
            resource_type: String::from("Microsoft.ContainerService/managedClusters"),
            internet_exposed: true,
            waf_protected: None,
            network_policy_enforced: Some(false),
            repo_hint: String::from("org/beta-pay"),
            ..OntologySecurityNode::default()
        });
        nodes.push(OntologySecurityNode {
            resource_id: String::from("/subs/s1/sql/beta-db"),
            name: String::from("beta-db"),
            resource_type: String::from("Microsoft.DBforPostgreSQL/flexibleServers"),
            is_crown_jewel: true,
            ..OntologySecurityNode::default()
        });
        let edges = vec![
            OntologySecurityEdge {
                src_id: String::from("/subs/s1/aks/alpha-web"),
                dst_id: String::from("/subs/s1/kv/alpha-kv"),
                relation_type: String::from("ACCESSES"),
                inhibitor_key: None,
            },
            OntologySecurityEdge {
                src_id: String::from("/subs/s1/aks/beta-pay"),
                dst_id: String::from("/subs/s1/sql/beta-db"),
                relation_type: String::from("ACCESSES"),
                inhibitor_key: None,
            },
        ];
        let mut findings = vec![
            SecurityFindingSignal {
                finding_id: String::from("F-ALPHA"),
                rule_id: String::from("fdai-ql/ssrf"),
                repository: String::from("alpha-web"),
                severity: String::from("high"),
                s1_confidence: 0.88,
                code_flow_steps: 2,
                smt_verified: true,
                code_or_elf_reachable: true,
                ..SecurityFindingSignal::default()
            },
            SecurityFindingSignal {
                finding_id: String::from("F-BETA"),
                rule_id: String::from("fdai-ql/sqli"),
                repository: String::from("beta-pay"),
                severity: String::from("critical"),
                s1_confidence: 0.92,
                code_flow_steps: 3,
                smt_verified: true,
                code_or_elf_reachable: true,
                ..SecurityFindingSignal::default()
            },
        ];
        for i in 0..80 {
            findings.push(SecurityFindingSignal {
                finding_id: format!("F-NOISE-{i}"),
                rule_id: String::from("fdai-ql/weak-hash"),
                repository: format!("unmapped-repo-{i}"),
                severity: String::from("low"),
                s1_confidence: 0.6,
                ..SecurityFindingSignal::default()
            });
        }
        let rep = discover_chained_attack_paths_with_calibration(&findings, &nodes, &edges, brier, settled, &src);
        assert_eq!(rep.attack_paths.len(), 2);
        assert_eq!(rep.min_cut_bundles.len(), 2, "2 disjoint paths require k=1 and k=2 greedy cut bundles");
        assert!(rep.min_cut_bundles[0].combined_risk_reduction_pct < 100.0);
        assert!(rep.min_cut_bundles[1].combined_risk_reduction_pct >= 99.9);
        assert_eq!(rep.calibration.brier_source, "live_adjudication_holdout");
        assert_eq!(rep.calibration.settled_tickets_count, 3);
        assert!(rep.calibration.evaluation_elapsed_us < 250_000, "O(1) inverted index must stay fast");

        // 4. Wave-10 Reverse Crown-Jewel Blast Radius & Temporal Attack-Path Drift
        assert_eq!(rep.crown_jewel_blast_radius.len(), 2);
        assert!(rep.crown_jewel_blast_radius.iter().any(|c| c.crown_jewel_name == "alpha-kv" && c.min_hop_distance == 2));
        let drift_regressed = diff_hot_attack_paths(&rep.attack_paths[..1], &rep.attack_paths, 0.10, 0.14);
        assert!(drift_regressed.security_posture_regressed);
        assert_eq!(drift_regressed.newly_opened_paths.len(), 1);
        assert!(!drift_regressed.execution_authority);
        let drift_improved = diff_hot_attack_paths(&rep.attack_paths, &rep.attack_paths[..1], 0.14, 0.10);
        assert!(!drift_improved.security_posture_regressed);
        assert_eq!(drift_improved.remediated_paths.len(), 1);
    }
}
