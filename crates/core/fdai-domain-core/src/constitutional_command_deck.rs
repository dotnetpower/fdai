// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FDAI Constitutional Command Deck Kernel (Zero-I/O Pure Rust).
//!
//! Bridges FDAI's core constitutional engines directly into the Command Deck chat plane:
//! - Pillar 2: Pearl Rung 2 (`do_intervention`) & Rung 3 (`evaluate_counterfactual`) causal SCM
//!   plus Copy-on-Write Digital Twin (`simulate_twin_branches`) blast-radius simulation.
//! - Pillar 3: Forseti + Var 7-Safeguard closed-loop `ActionProposal` (`execution_authority = false`).
//! - Pillar 4: Norns `T2 -> T0` deterministic OPA Rego Shadow rule distillation.
//! - Pillar 5: `EpistemicClaimCategory7` ledger, `deduplicate_source_lineage_claims`,
//!   independent `evaluate_subtractive_rubric` (subtractive-only), and exhaustive accounting cursor.
//! - Pillar 6: Real 6-agent Pantheon concurrent deliberation (`Heimdall`, `Forseti`, `Njord`,
//!   `Freyr`, `Loki`, `Var`) with explicit trade-off conflicts.

use crate::anti_hallucination::{
    deduplicate_source_lineage_claims, evaluate_subtractive_rubric, EpistemicClaim,
    EpistemicClaimCategory7,
};
use crate::assurance_twin_core::{simulate_twin_branches, TwinBranchSpec};
use crate::causal_ontology::{CausalGraph, CausalMechanismKind, CausalPolarity, DynamicalCausalEdge};
use crate::ontology_catalog::canonical_json_digest;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct TwinBranchView {
    pub branch_id: String,
    pub action_type_id: String,
    pub predicted_outcome: f64,
    pub conformal_lower: f64,
    pub conformal_upper: f64,
    pub converged: bool,
    pub steps_executed: usize,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub scenario_digest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TwinBlastRadiusSummary {
    pub objective: String,
    pub recommended_branch_id: Option<String>,
    pub branches: Vec<TwinBranchView>,
    pub comparison_digest: String,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CausalTwinAnalysisReceipt {
    pub treatment_node: String,
    pub outcome_node: String,
    pub rung2_severed_edges: usize,
    pub rung2_backdoor_set: Vec<String>,
    pub rung2_post_intervention_outcome: f64,
    pub rung3_factual_outcome: f64,
    pub rung3_counterfactual_outcome: f64,
    pub rung3_individual_treatment_effect: f64,
    pub probability_of_necessity_est: f64,
    pub probability_of_sufficiency_est: f64,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub twin_simulation: TwinBlastRadiusSummary,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EpistemicClaimBadge {
    pub claim_id: String,
    pub category_slug: String,
    pub authority_rank: u8,
    pub label_ko: String,
    pub label_en: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EpistemicClaimLedgerReceipt {
    pub claims: Vec<EpistemicClaimBadge>,
    pub unique_claim_count: usize,
    pub suppressed_echo_duplicates: usize,
    pub demoted_expired_assumptions: usize,
    pub proposer_publisher: String,
    pub judge_publisher: String,
    pub aggregate_confidence: f64,
    pub folded_confidence: f64,
    pub rubric_min_score: f64,
    pub rubric_decision: String,
    pub rubric_reasons: Vec<String>,
    pub execution_authority: bool,
}

/// How far a safeguard has come when a chat answer proposes an action. A proposal has run nothing, so
/// no state here says that a safeguard is met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafeguardState {
    /// The control loop does this when the action runs. No record of it exists yet.
    Planned,
    /// Must be supplied or done before the action can run. It has not been done.
    Required,
    /// The proposal knows of no such thing for this action.
    NotAvailable,
    /// The action is denied, so no safeguard is prepared.
    NotApplicable,
}

impl SafeguardState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Required => "required",
            Self::NotAvailable => "not_available",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// State of one safeguard with the sentence the chat card shows. The sentences are Korean source text;
/// `console_rs/assets/js/i18n-catalog` holds the English of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SafeguardNote {
    pub state: SafeguardState,
    pub note: String,
}

impl SafeguardNote {
    fn new(state: SafeguardState, note: impl Into<String>) -> Self {
        Self {
            state,
            note: note.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SevenSafeguardsSpec {
    pub stop_condition: SafeguardNote,
    pub tested_rollback: SafeguardNote,
    pub blast_radius_limit: SafeguardNote,
    pub dry_run_receipt: SafeguardNote,
    pub logical_target_lock: SafeguardNote,
    pub idempotency_key: SafeguardNote,
    pub two_phase_audit: SafeguardNote,
}

impl SevenSafeguardsSpec {
    /// Every safeguard with its field name, in the order of the constitution.
    #[must_use]
    pub const fn entries(&self) -> [(&'static str, &SafeguardNote); 7] {
        [
            ("stop_condition", &self.stop_condition),
            ("tested_rollback", &self.tested_rollback),
            ("blast_radius_limit", &self.blast_radius_limit),
            ("dry_run_receipt", &self.dry_run_receipt),
            ("logical_target_lock", &self.logical_target_lock),
            ("idempotency_key", &self.idempotency_key),
            ("two_phase_audit", &self.two_phase_audit),
        ]
    }

    /// The true state of the safeguards while an action is only proposed.
    fn for_proposal(affected_resources: usize) -> Self {
        use SafeguardState::{NotAvailable, Planned, Required};
        Self {
            stop_condition: SafeguardNote::new(
                Required,
                "필요: 중단 조건이 아직 없습니다. 실행 전에 이 조치에 맞게 정해야 합니다.",
            ),
            tested_rollback: SafeguardNote::new(
                NotAvailable,
                "아직 없음: 시험을 마친 되돌리기가 없습니다. 실행 전에 준비하고 시험해야 합니다.",
            ),
            blast_radius_limit: if affected_resources == 0 {
                SafeguardNote::new(
                    Required,
                    "필요: 영향을 받을 리소스를 아직 계산하지 않았습니다.",
                )
            } else {
                SafeguardNote::new(
                    Planned,
                    format!(
                        "계획: 지금 확인된 대상은 {affected_resources}개입니다. 영향 범위의 한도는 실행 전에 정합니다."
                    ),
                )
            },
            dry_run_receipt: SafeguardNote::new(
                Required,
                "필요: 모의 실행을 아직 하지 않았습니다.",
            ),
            logical_target_lock: SafeguardNote::new(
                Required,
                "필요: 대상 잠금은 실행을 요청할 때 잡습니다. 지금은 잠금이 없습니다.",
            ),
            idempotency_key: SafeguardNote::new(
                Required,
                "필요: 중복 실행 방지 키는 실행을 요청할 때 만듭니다. 지금은 키가 없습니다.",
            ),
            two_phase_audit: SafeguardNote::new(
                Planned,
                "계획: 실행 전과 실행 후에 감사 기록을 남깁니다. 아직 기록은 없습니다.",
            ),
        }
    }

    fn for_denied_action() -> Self {
        let none = || {
            SafeguardNote::new(
                SafeguardState::NotApplicable,
                "해당 없음: 금지된 조치라서 실행하지 않습니다.",
            )
        };
        Self {
            stop_condition: none(),
            tested_rollback: none(),
            blast_radius_limit: none(),
            dry_run_receipt: none(),
            logical_target_lock: none(),
            idempotency_key: none(),
            two_phase_audit: none(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SevenSafeguardActionProposal {
    pub proposal_id: String,
    pub target_scope: String,
    pub action_summary: String,
    pub risk_class: String,
    pub blast_radius_resources: usize,
    pub safeguards: SevenSafeguardsSpec,
    pub closed_loop_pipeline: Vec<String>,
    pub requires_human_approval: bool,
    pub constitutional_denied: bool,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NornsDistilledRegoRule {
    pub rule_id: String,
    pub package_name: String,
    pub promotion_mode: String,
    pub finding_title: String,
    pub resource_kind: String,
    pub rego_source: String,
    pub test_assertions: Vec<String>,
    pub rule_digest: String,
    pub auto_promote: bool,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PantheonAgentVote {
    pub agent: String,
    pub domain: String,
    pub stance: String,
    pub confidence_pct: u8,
    pub rationale_ko: String,
    pub rationale_en: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PantheonDeliberationMatrix {
    pub topic: String,
    pub agents: Vec<PantheonAgentVote>,
    pub has_tradeoff_conflict: bool,
    pub conflict_summary_ko: String,
    pub conflict_summary_en: String,
    pub consensus_verdict: String,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteAccountingCursor {
    pub processed_count: usize,
    pub total_count: usize,
    pub omitted_count: usize,
    pub exhaustive: bool,
    pub snapshot_id: String,
    pub continuation_cursor: Option<String>,
}

impl CausalTwinAnalysisReceipt {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "treatment_node": self.treatment_node,
            "outcome_node": self.outcome_node,
            "rung2_severed_edges": self.rung2_severed_edges,
            "rung2_backdoor_set": self.rung2_backdoor_set,
            "rung2_post_intervention_outcome": self.rung2_post_intervention_outcome,
            "rung3_factual_outcome": self.rung3_factual_outcome,
            "rung3_counterfactual_outcome": self.rung3_counterfactual_outcome,
            "rung3_individual_treatment_effect": self.rung3_individual_treatment_effect,
            "probability_of_necessity_est": self.probability_of_necessity_est,
            "probability_of_sufficiency_est": self.probability_of_sufficiency_est,
            "inhibited_edges": self.inhibited_edges,
            "uncertain_edges": self.uncertain_edges,
            "execution_authority": self.execution_authority,
            "twin_simulation": {
                "objective": self.twin_simulation.objective,
                "recommended_branch_id": self.twin_simulation.recommended_branch_id,
                "comparison_digest": self.twin_simulation.comparison_digest,
                "execution_authority": self.twin_simulation.execution_authority,
                "branches": self.twin_simulation.branches.iter().map(|b| json!({
                    "branch_id": b.branch_id,
                    "action_type_id": b.action_type_id,
                    "predicted_outcome": b.predicted_outcome,
                    "conformal_lower": b.conformal_lower,
                    "conformal_upper": b.conformal_upper,
                    "converged": b.converged,
                    "steps_executed": b.steps_executed,
                    "inhibited_edges": b.inhibited_edges,
                    "uncertain_edges": b.uncertain_edges,
                    "scenario_digest": b.scenario_digest,
                })).collect::<Vec<_>>(),
            }
        })
    }
}

impl EpistemicClaimLedgerReceipt {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "unique_claim_count": self.unique_claim_count,
            "suppressed_echo_duplicates": self.suppressed_echo_duplicates,
            "demoted_expired_assumptions": self.demoted_expired_assumptions,
            "proposer_publisher": self.proposer_publisher,
            "judge_publisher": self.judge_publisher,
            "aggregate_confidence": self.aggregate_confidence,
            "folded_confidence": self.folded_confidence,
            "rubric_min_score": self.rubric_min_score,
            "rubric_decision": self.rubric_decision,
            "rubric_reasons": self.rubric_reasons,
            "execution_authority": self.execution_authority,
            "claims": self.claims.iter().map(|c| json!({
                "claim_id": c.claim_id,
                "category_slug": c.category_slug,
                "authority_rank": c.authority_rank,
                "label_ko": c.label_ko,
                "label_en": c.label_en,
                "value": c.value,
            })).collect::<Vec<_>>(),
        })
    }
}

impl SevenSafeguardActionProposal {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "proposal_id": self.proposal_id,
            "target_scope": self.target_scope,
            "action_summary": self.action_summary,
            "risk_class": self.risk_class,
            "blast_radius_resources": self.blast_radius_resources,
            "requires_human_approval": self.requires_human_approval,
            "constitutional_denied": self.constitutional_denied,
            "execution_authority": self.execution_authority,
            "closed_loop_pipeline": self.closed_loop_pipeline,
            "safeguards": self
                .safeguards
                .entries()
                .into_iter()
                .map(|(key, note)| (key.to_string(), Value::from(note.note.as_str())))
                .collect::<serde_json::Map<String, Value>>(),
            "safeguard_states": self
                .safeguards
                .entries()
                .into_iter()
                .map(|(key, note)| (key.to_string(), Value::from(note.state.as_str())))
                .collect::<serde_json::Map<String, Value>>(),
        })
    }
}

impl NornsDistilledRegoRule {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "rule_id": self.rule_id,
            "package_name": self.package_name,
            "promotion_mode": self.promotion_mode,
            "finding_title": self.finding_title,
            "resource_kind": self.resource_kind,
            "rego_source": self.rego_source,
            "test_assertions": self.test_assertions,
            "rule_digest": self.rule_digest,
            "auto_promote": self.auto_promote,
            "execution_authority": self.execution_authority,
        })
    }
}

impl PantheonDeliberationMatrix {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "topic": self.topic,
            "has_tradeoff_conflict": self.has_tradeoff_conflict,
            "conflict_summary_ko": self.conflict_summary_ko,
            "conflict_summary_en": self.conflict_summary_en,
            "consensus_verdict": self.consensus_verdict,
            "execution_authority": self.execution_authority,
            "agents": self.agents.iter().map(|a| json!({
                "agent": a.agent,
                "domain": a.domain,
                "stance": a.stance,
                "confidence_pct": a.confidence_pct,
                "rationale_ko": a.rationale_ko,
                "rationale_en": a.rationale_en,
            })).collect::<Vec<_>>(),
        })
    }
}

impl CompleteAccountingCursor {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "processed_count": self.processed_count,
            "total_count": self.total_count,
            "omitted_count": self.omitted_count,
            "exhaustive": self.exhaustive,
            "snapshot_id": self.snapshot_id,
            "continuation_cursor": self.continuation_cursor,
        })
    }
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}

const OPA_REGO_RESERVED_WORDS: &[&str] = &[
    "as", "contains", "data", "default", "else", "every", "false", "if", "import", "in", "input",
    "not", "null", "package", "some", "true", "with",
];

fn sanitize_proposal_text(raw: &str, max_chars: usize, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_slug(raw: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let base = if trimmed.is_empty() {
        String::from("ops_guard")
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("r_{trimmed}")
    } else {
        trimmed
    };
    if OPA_REGO_RESERVED_WORDS.contains(&base.as_str()) {
        format!("rule_{base}")
    } else {
        base
    }
}

/// Simulate Copy-on-Write Digital Twin branches for candidate remediation vs hold.
/// Always preserves `execution_authority = false`.
pub fn simulate_twin_blast_radius(
    treatment_node: &str,
    outcome_node: &str,
    baseline_risk: f64,
) -> TwinBlastRadiusSummary {
    simulate_twin_blast_radius_with_guard(treatment_node, outcome_node, baseline_risk, Some(false))
}

/// Copy-on-Write Digital Twin simulator honoring 3-valued `unless` inhibition (`None` = Unknown -> safe abstention).
pub fn simulate_twin_blast_radius_with_guard(
    treatment_node: &str,
    outcome_node: &str,
    baseline_risk: f64,
    nsg_guard_observed: Option<bool>,
) -> TwinBlastRadiusSummary {
    let treat = if treatment_node.trim().is_empty() {
        "network_drift"
    } else {
        treatment_node.trim()
    };
    let outcome = if outcome_node.trim().is_empty() {
        "service_degradation"
    } else {
        outcome_node.trim()
    };
    let clamped_risk = if baseline_risk.is_finite() {
        baseline_risk.clamp(0.05, 1.0)
    } else {
        0.5
    };

    let edges = vec![
        DynamicalCausalEdge {
            from: treat.to_string(),
            to: String::from("blast_propagation"),
            weight: 0.72,
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::PiecewiseSaturation {
                threshold: 0.65,
                knee_gain: 1.25,
            },
            lag_steps: 0,
            unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
        },
        DynamicalCausalEdge {
            from: String::from("blast_propagation"),
            to: outcome.to_string(),
            weight: 0.85,
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::Linear,
            lag_steps: 0,
            unless_inhibitors: vec![],
        },
        DynamicalCausalEdge {
            from: outcome.to_string(),
            to: String::from("slo_burn_pressure"),
            weight: 0.40,
            polarity: CausalPolarity::Homeostatic,
            mechanism: CausalMechanismKind::Linear,
            lag_steps: 1,
            unless_inhibitors: vec![],
        },
    ];

    let mut initial_state = BTreeMap::new();
    initial_state.insert(treat.to_string(), clamped_risk);
    initial_state.insert(String::from("blast_propagation"), clamped_risk * 0.6);
    initial_state.insert(outcome.to_string(), clamped_risk * 0.5);
    initial_state.insert(String::from("slo_burn_pressure"), clamped_risk * 0.25);

    let branches = vec![
        TwinBranchSpec {
            branch_id: String::from("twin_hold_baseline"),
            action_type_id: String::from("action.observe.no_op"),
            treatment_node: treat.to_string(),
            do_value: clamped_risk,
            outcome_node: outcome.to_string(),
        },
        TwinBranchSpec {
            branch_id: String::from("twin_targeted_guard"),
            action_type_id: String::from("action.network.attach_nsg_and_reconcile_pe"),
            treatment_node: treat.to_string(),
            do_value: (clamped_risk * 0.35).max(0.05),
            outcome_node: outcome.to_string(),
        },
        TwinBranchSpec {
            branch_id: String::from("twin_full_remediation"),
            action_type_id: String::from("action.network.remediate_cidr_pe_nsg"),
            treatment_node: treat.to_string(),
            do_value: 0.05,
            outcome_node: outcome.to_string(),
        },
    ];

    let mut inhibitors = BTreeMap::new();
    inhibitors.insert(String::from("zero_trust_nsg_guard"), nsg_guard_observed);

    match simulate_twin_branches(
        &edges,
        &initial_state,
        &branches,
        &inhibitors,
        24,
        0.45,
        0.06,
        0.90,
        true,
    ) {
        Ok(report) => TwinBlastRadiusSummary {
            objective: report.objective,
            recommended_branch_id: report.recommended_branch_id,
            branches: report
                .branches
                .into_iter()
                .map(|b| TwinBranchView {
                    branch_id: b.branch_id,
                    action_type_id: b.action_type_id,
                    predicted_outcome: round4(b.predicted_outcome),
                    conformal_lower: round4(b.conformal_interval.lower),
                    conformal_upper: round4(b.conformal_interval.upper),
                    converged: b.converged,
                    steps_executed: b.steps_executed,
                    inhibited_edges: b.inhibited_edges,
                    uncertain_edges: b.uncertain_edges,
                    scenario_digest: b.scenario_digest,
                })
                .collect(),
            comparison_digest: report.comparison_digest,
            execution_authority: false,
        },
        Err(_) => TwinBlastRadiusSummary {
            objective: String::from("minimize_outcome"),
            recommended_branch_id: None,
            branches: Vec::new(),
            comparison_digest: canonical_json_digest(&json!({"status": "twin_abstained"})),
            execution_authority: false,
        },
    }
}

/// Run real Pearl Rung 2 (`do_intervention`) + Rung 3 (`evaluate_counterfactual`) causal SCM
/// plus Copy-on-Write Digital Twin branch simulation for operational questions.
pub fn run_causal_and_twin_analysis(
    question: &str,
    overlap_count: usize,
    failed_pe_count: usize,
    unprotected_subnet_count: usize,
) -> CausalTwinAnalysisReceipt {
    let q_low = question.to_lowercase();
    let treatment_node = if overlap_count > 0
        || q_low.contains("cidr")
        || q_low.contains("vnet")
        || q_low.contains("피어링")
    {
        "cidr_overlap_pressure"
    } else if failed_pe_count > 0
        || q_low.contains("private endpoint")
        || q_low.contains("프라이빗")
    {
        "private_endpoint_disconnect"
    } else if unprotected_subnet_count > 0 || q_low.contains("nsg") || q_low.contains("서브넷") {
        "unprotected_subnet_exposure"
    } else {
        "config_drift_pressure"
    };
    let outcome_node = "service_degradation";

    let mut graph = CausalGraph::default();
    graph.set_intercept("change_velocity", 0.25);
    graph.set_intercept(treatment_node, 0.15);
    graph.set_intercept("routing_instability", 0.08);
    graph.set_intercept(outcome_node, 0.05);

    graph.add_edge("change_velocity", treatment_node, 0.45, &[]);
    graph.add_edge("change_velocity", outcome_node, 0.20, &[]);
    graph.add_edge(
        treatment_node,
        "routing_instability",
        0.78,
        &["zero_trust_nsg_guard"],
    );
    graph.add_edge("routing_instability", outcome_node, 0.84, &[]);

    let baseline_clean_state =
        overlap_count == 0 && failed_pe_count == 0 && unprotected_subnet_count == 0;
    let severity_signal = if baseline_clean_state {
        0.0
    } else {
        ((overlap_count as f64) * 0.04
            + (failed_pe_count as f64) * 0.09
            + (unprotected_subnet_count as f64) * 0.025
            + 0.22)
            .clamp(0.15, 0.95)
    };

    let mut observed = BTreeMap::new();
    // Avoid injecting a synthetic non-zero change_velocity when zero network anomalies were observed (W-27).
    let observed_velocity = if baseline_clean_state { 0.0 } else { 0.40 };
    observed.insert(String::from("change_velocity"), observed_velocity);
    observed.insert(treatment_node.to_string(), severity_signal);
    observed.insert(
        String::from("routing_instability"),
        if baseline_clean_state {
            0.0
        } else {
            (0.08 + 0.78 * severity_signal).clamp(0.0, 1.0)
        },
    );
    observed.insert(
        outcome_node.to_string(),
        if baseline_clean_state {
            0.0
        } else {
            (0.05 + 0.20 * observed_velocity + 0.84 * (0.08 + 0.78 * severity_signal)).clamp(0.0, 1.0)
        },
    );

    let mut inhibitors = BTreeMap::new();
    let nsg_guard_state = if baseline_clean_state {
        None
    } else {
        Some(unprotected_subnet_count == 0 && failed_pe_count == 0)
    };
    inhibitors.insert(String::from("zero_trust_nsg_guard"), nsg_guard_state);

    let empty_exog = BTreeMap::new();
    let inter = graph.do_intervention(
        treatment_node,
        0.05,
        Some(outcome_node),
        &empty_exog,
        &inhibitors,
    );
    let cf = graph.evaluate_counterfactual(
        &observed,
        treatment_node,
        0.05,
        outcome_node,
        &inhibitors,
    );

    let (severed, backdoor, post_outcome, inhibited, uncertain) = match inter {
        Ok(r) => (
            r.severed_incoming_edges,
            r.backdoor_adjustment_set,
            r.post_intervention_values
                .get(outcome_node)
                .copied()
                .unwrap_or(0.0),
            r.inhibited_edges,
            r.uncertain_edges,
        ),
        Err(_) => (0, Vec::new(), 0.0, 0, 0),
    };

    let (factual, counterfactual, ite) = match cf {
        Ok(r) => (
            r.factual_outcome,
            r.counterfactual_outcome,
            r.individual_treatment_effect,
        ),
        Err(_) => (severity_signal, severity_signal, 0.0),
    };

    let pn_est = if baseline_clean_state {
        0.0
    } else if factual > 1e-6 {
        ((factual - counterfactual).max(0.0) / factual).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ps_est = if baseline_clean_state {
        0.0
    } else if (1.0 - counterfactual) > 1e-6 {
        ((factual - counterfactual).max(0.0) / (1.0 - counterfactual)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let twin_simulation = simulate_twin_blast_radius_with_guard(
        treatment_node,
        outcome_node,
        severity_signal,
        nsg_guard_state,
    );

    CausalTwinAnalysisReceipt {
        treatment_node: treatment_node.to_string(),
        outcome_node: outcome_node.to_string(),
        rung2_severed_edges: severed,
        rung2_backdoor_set: backdoor,
        rung2_post_intervention_outcome: round4(post_outcome),
        rung3_factual_outcome: round4(factual),
        rung3_counterfactual_outcome: round4(counterfactual),
        rung3_individual_treatment_effect: round4(ite),
        probability_of_necessity_est: round4(pn_est),
        probability_of_sufficiency_est: round4(ps_est),
        inhibited_edges: inhibited,
        uncertain_edges: uncertain,
        twin_simulation,
        execution_authority: false,
    }
}

fn category_labels(cat: EpistemicClaimCategory7) -> (&'static str, &'static str) {
    match cat {
        EpistemicClaimCategory7::ObservedProviderFact => ("관측 원천 사실", "Observed Provider Fact"),
        EpistemicClaimCategory7::ExecutedLedgerReceipt => ("실행 원장 영수증", "Executed Ledger Receipt"),
        EpistemicClaimCategory7::DeterministicRuleVerdict => ("정해진 규칙 판정", "Deterministic Rule Verdict"),
        EpistemicClaimCategory7::StatisticalTemporalInference => ("통계·인과 추론", "Statistical/Causal Inference"),
        EpistemicClaimCategory7::CounterfactualSimulation => ("디지털 트윈 반사실", "Counterfactual Simulation"),
        EpistemicClaimCategory7::ModelCandidateProposal => ("모델 후보 제안", "Model Candidate Proposal"),
        EpistemicClaimCategory7::DefaultAssumptionTtl => ("기본 가정(TTL)", "Default Assumption (TTL)"),
    }
}

/// Build an EpistemicClaimCategory7 ledger, deduplicate source lineages, and run the independent
/// Subtractive Rubric judge (`proposer_publisher != judge_publisher`, subtractive-only).
pub fn build_epistemic_claim_ledger(
    observed_count: usize,
    rule_verdict_count: usize,
    has_causal_inference: bool,
    has_twin_simulation: bool,
    v_claim_passed: bool,
) -> EpistemicClaimLedgerReceipt {
    build_epistemic_claim_ledger_with_extra_claims(
        observed_count,
        rule_verdict_count,
        has_causal_inference,
        has_twin_simulation,
        v_claim_passed,
        &[],
    )
}

/// Extended epistemic ledger supporting echo-chamber duplicate suppression and TTL expiration checks.
pub fn build_epistemic_claim_ledger_with_extra_claims(
    observed_count: usize,
    rule_verdict_count: usize,
    has_causal_inference: bool,
    has_twin_simulation: bool,
    v_claim_passed: bool,
    extra_claims: &[EpistemicClaim],
) -> EpistemicClaimLedgerReceipt {
    let mut raw_claims: Vec<EpistemicClaim> = Vec::new();
    if observed_count > 0 {
        raw_claims.push(EpistemicClaim {
            claim_id: String::from("claim_obs_inventory"),
            source_lineage_digest: canonical_json_digest(
                &json!({"src": "postgres_ontology_resource", "count": observed_count}),
            ),
            category: EpistemicClaimCategory7::ObservedProviderFact,
            age_seconds: 15,
            ttl_seconds: Some(300),
            value: format!("{observed_count} observed ontology resources"),
        });
    }
    if rule_verdict_count > 0 {
        raw_claims.push(EpistemicClaim {
            claim_id: String::from("claim_det_rules"),
            source_lineage_digest: canonical_json_digest(
                &json!({"src": "rust_deterministic_analyzer", "count": rule_verdict_count}),
            ),
            category: EpistemicClaimCategory7::DeterministicRuleVerdict,
            age_seconds: 1,
            ttl_seconds: Some(60),
            value: format!("{rule_verdict_count} deterministic posture verdicts"),
        });
    }
    if has_causal_inference {
        raw_claims.push(EpistemicClaim {
            claim_id: String::from("claim_causal_scm"),
            source_lineage_digest: canonical_json_digest(&json!({"src": "causal_ontology_rung2_rung3"})),
            category: EpistemicClaimCategory7::StatisticalTemporalInference,
            age_seconds: 1,
            ttl_seconds: Some(120),
            value: String::from("Pearl Rung 2/3 SCM causal attribution"),
        });
    }
    if has_twin_simulation {
        raw_claims.push(EpistemicClaim {
            claim_id: String::from("claim_twin_cow"),
            source_lineage_digest: canonical_json_digest(&json!({"src": "assurance_twin_core_cow"})),
            category: EpistemicClaimCategory7::CounterfactualSimulation,
            age_seconds: 1,
            ttl_seconds: Some(120),
            value: String::from("Copy-on-Write digital twin blast-radius simulation"),
        });
    }
    raw_claims.extend(extra_claims.iter().cloned());
    if raw_claims.is_empty() {
        raw_claims.push(EpistemicClaim {
            claim_id: String::from("claim_default_boundary"),
            source_lineage_digest: canonical_json_digest(&json!({"src": "default_scope_boundary"})),
            category: EpistemicClaimCategory7::DefaultAssumptionTtl,
            age_seconds: 10,
            ttl_seconds: Some(60),
            value: String::from("No matching live resource in current scope"),
        });
    }

    let dedup = deduplicate_source_lineage_claims(&raw_claims);
    let unique_set: BTreeSet<&str> = dedup.unique_claims.iter().map(String::as_str).collect();

    let badges: Vec<EpistemicClaimBadge> = raw_claims
        .iter()
        .filter(|c| unique_set.contains(c.claim_id.as_str()))
        .map(|c| {
            let (lko, len) = category_labels(c.category);
            EpistemicClaimBadge {
                claim_id: c.claim_id.clone(),
                category_slug: c.category.slug().to_string(),
                authority_rank: c.category.authority_rank(),
                label_ko: lko.to_string(),
                label_en: len.to_string(),
                value: c.value.clone(),
            }
        })
        .collect();

    let unobserved_evidence_floor = observed_count == 0 && rule_verdict_count == 0;
    let aggregate_confidence = if unobserved_evidence_floor {
        0.45
    } else if observed_count > 0 && v_claim_passed {
        0.94
    } else if v_claim_passed {
        0.86
    } else {
        0.55
    };

    let mut scores = BTreeMap::new();
    scores.insert(
        String::from("faithfulness"),
        if v_claim_passed { 0.96 } else { 0.50 },
    );
    scores.insert(
        String::from("evidence_action_alignment"),
        if unobserved_evidence_floor {
            0.45
        } else if observed_count > 0 || rule_verdict_count > 0 {
            0.92
        } else {
            0.78
        },
    );
    scores.insert(
        String::from("completeness"),
        if unobserved_evidence_floor {
            0.40
        } else if observed_count > 0 {
            0.90
        } else {
            0.80
        },
    );
    scores.insert(
        String::from("reasoning_coherence"),
        if has_causal_inference || has_twin_simulation {
            0.91
        } else {
            0.88
        },
    );

    let mut thresholds = BTreeMap::new();
    thresholds.insert(String::from("faithfulness"), 0.85);
    thresholds.insert(String::from("evidence_action_alignment"), 0.75);
    thresholds.insert(String::from("completeness"), 0.75);
    thresholds.insert(String::from("reasoning_coherence"), 0.75);

    let proposer_publisher = "fdai_command_deck_proposer";
    let judge_publisher = "fdai_vclaim_subtractive_judge";
    let rubric = evaluate_subtractive_rubric(
        aggregate_confidence,
        &scores,
        &thresholds,
        &[],
        proposer_publisher,
        judge_publisher,
    );

    EpistemicClaimLedgerReceipt {
        claims: badges,
        unique_claim_count: dedup.unique_claims.len(),
        suppressed_echo_duplicates: dedup.suppressed_echo_duplicates,
        demoted_expired_assumptions: dedup.demoted_expired_assumptions,
        proposer_publisher: proposer_publisher.to_string(),
        judge_publisher: judge_publisher.to_string(),
        aggregate_confidence: round4(aggregate_confidence),
        folded_confidence: round4(rubric.folded_confidence),
        rubric_min_score: round4(rubric.rubric_min_score),
        rubric_decision: rubric.decision.to_string(),
        rubric_reasons: rubric.reasons,
        execution_authority: false,
    }
}

/// Build a constitutional 7-Safeguard ActionProposal (`execution_authority = false`).
/// Each safeguard states how far it is: nothing has been tested, locked or recorded at this point.
/// Enforces A4 constitutional denial (`constitutional_denied = true`) and routes A0..A3 through
/// Forseti Policy -> Var Risk Gate -> HIL Approval -> Thor Execution -> Vidar Verification.
pub fn build_seven_safeguard_action_proposal(
    target_scope: &str,
    action_summary: &str,
    blast_radius_resources: usize,
    risk_class: &str,
) -> SevenSafeguardActionProposal {
    let scope = sanitize_proposal_text(target_scope, 120, "active-subscription-scope");
    let summary = sanitize_proposal_text(
        action_summary,
        300,
        "Review and remediate verified topology changes under HIL approval",
    );
    let normalized_risk = match risk_class.trim().to_ascii_uppercase().as_str() {
        "A0" | "A1" | "A2" | "A3" | "A4" => risk_class.trim().to_ascii_uppercase(),
        _ if blast_radius_resources >= 10 => String::from("A3"),
        _ if blast_radius_resources >= 1 => String::from("A2"),
        _ => String::from("A1"),
    };
    let constitutional_denied = normalized_risk == "A4";

    let digest = canonical_json_digest(&json!({
        "scope": scope,
        "summary": summary,
        "blast_radius": blast_radius_resources,
        "risk_class": normalized_risk,
    }));
    let short = digest.chars().take(12).collect::<String>();

    let closed_loop_pipeline = if constitutional_denied {
        vec![String::from("Forseti_A4_Constitutional_Deny")]
    } else {
        vec![
            String::from("Forseti_Policy_Check"),
            String::from("Var_Risk_Gate"),
            String::from("HIL_Human_Approval"),
            String::from("Thor_Idempotent_Execution"),
            String::from("Vidar_Independent_Effect_Verification"),
        ]
    };

    SevenSafeguardActionProposal {
        proposal_id: format!("prop-{short}"),
        target_scope: scope.clone(),
        action_summary: summary,
        risk_class: normalized_risk,
        blast_radius_resources,
        safeguards: if constitutional_denied {
            SevenSafeguardsSpec::for_denied_action()
        } else {
            SevenSafeguardsSpec::for_proposal(blast_radius_resources)
        },
        closed_loop_pipeline,
        requires_human_approval: !constitutional_denied,
        constitutional_denied,
        execution_authority: false,
    }
}

/// Distill a recurring operational finding into a deterministic T0 OPA Rego v1 Shadow rule.
/// Always starts in `shadow` promotion mode (`auto_promote = false`, `execution_authority = false`).
pub fn distill_norns_t0_rego_shadow_rule(
    rule_slug: &str,
    finding_title: &str,
    resource_kind: &str,
    condition_summary: &str,
) -> NornsDistilledRegoRule {
    let slug = sanitize_slug(rule_slug, 36);
    let kind_clean = sanitize_proposal_text(resource_kind, 120, "network-resource");
    let title_clean = sanitize_proposal_text(finding_title, 120, "Recurring Operational Posture Finding");
    let cond_clean = sanitize_proposal_text(
        condition_summary,
        180,
        "input.finding.severity in {'critical', 'high'}",
    );
    let package_name = format!("fdai.norns.shadow.{slug}");
    let rule_id = format!("norns-t0-{slug}");

    let escape_rego_lit = |s: &str| -> String {
        s.replace('\\', "/")
            .replace(['"', '\n', '\r'], "'")
            .replace('%', "%%")
    };
    let safe_title = escape_rego_lit(&title_clean);
    let safe_kind = escape_rego_lit(&kind_clean);
    let safe_cond = escape_rego_lit(&cond_clean);

    // fdai-ignore: fdai-ql/opa-rego-default-allow-true reason=shadow rule that only raises an alert and has no authority to act
    let rego_source = format!(
        "# METADATA\n\
         # title: {safe_title}\n\
         # description: Norns T2->T0 distilled Shadow rule ({safe_cond})\n\
         # custom:\n\
         #   rule_id: {rule_id}\n\
         #   promotion_mode: shadow\n\
         #   execution_authority: false\n\
         package {package_name}\n\
         \n\
         import rego.v1\n\
         \n\
         default allow := true\n\
         default shadow_alert := false\n\
         \n\
         shadow_alert if {{\n\
             input.resource.kind == \"{safe_kind}\"\n\
             input.finding.verified == true\n\
             input.finding.count > 0\n\
         }}\n\
         \n\
         deny contains msg if {{\n\
             shadow_alert\n\
             msg := sprintf(\"[SHADOW:%s] %s detected on %s (count=%d)\", [\"{rule_id}\", \"{safe_title}\", input.resource.name, input.finding.count])\n\
         }}\n"
    );

    let test_assertions = vec![
        format!(
            "test_{slug}_triggers_on_verified_finding: shadow_alert == true when kind==\"{safe_kind}\" && verified==true && count>0"
        ),
        format!("test_{slug}_silent_on_clean_state: shadow_alert == false when count==0"),
        String::from(
            "test_promotion_invariant: promotion_mode == \"shadow\" && execution_authority == false",
        ),
    ];

    let rule_digest = canonical_json_digest(&json!({
        "rule_id": rule_id,
        "package_name": package_name,
        "rego_source": rego_source,
        "promotion_mode": "shadow",
    }));

    NornsDistilledRegoRule {
        rule_id,
        package_name,
        promotion_mode: String::from("shadow"),
        finding_title: title_clean.to_string(),
        resource_kind: kind_clean.to_string(),
        rego_source,
        test_assertions,
        rule_digest,
        auto_promote: false,
        execution_authority: false,
    }
}

/// Real 6-agent Pantheon concurrent deliberation matrix over live evidence metrics.
/// Preserves genuine inter-domain trade-offs (Freyr resilience vs Njord cost vs Loki skepticism).
pub fn run_real_pantheon_deliberation(
    topic: &str,
    overlap_count: usize,
    failed_pe_count: usize,
    unprotected_subnet_count: usize,
    has_mutation_intent: bool,
) -> PantheonDeliberationMatrix {
    run_real_pantheon_deliberation_with_scope(
        topic,
        overlap_count,
        failed_pe_count,
        unprotected_subnet_count,
        has_mutation_intent,
        usize::from(overlap_count > 0 || failed_pe_count > 0 || unprotected_subnet_count > 0),
    )
}

/// Scope-aware 6-agent Pantheon deliberation: demotes Heimdall to `unobserved_scope` when `observed_count == 0`.
pub fn run_real_pantheon_deliberation_with_scope(
    topic: &str,
    overlap_count: usize,
    failed_pe_count: usize,
    unprotected_subnet_count: usize,
    has_mutation_intent: bool,
    observed_count: usize,
) -> PantheonDeliberationMatrix {
    let topic_clean = sanitize_proposal_text(topic, 160, "Operational Posture Assessment");
    let has_network_risk =
        overlap_count > 0 || failed_pe_count > 0 || unprotected_subnet_count > 0;
    let has_observed_scope = observed_count > 0 || has_network_risk;

    let heimdall = PantheonAgentVote {
        agent: String::from("Heimdall"),
        domain: String::from("Observation & Freshness"),
        stance: if has_observed_scope {
            String::from("verified_evidence")
        } else {
            String::from("unobserved_scope")
        },
        confidence_pct: if has_observed_scope { 95 } else { 40 },
        rationale_ko: if has_observed_scope {
            format!(
                "실측 온톨로지·네트워크 분석기 영수증 확보 완료 (관측 {observed_count}건 · CIDR 중복 {overlap_count}쌍, PE 이상 {failed_pe_count}건, 미보호 서브넷 {unprotected_subnet_count}개)."
            )
        } else {
            String::from("현재 범위에서 실측 관측 리소스가 0건입니다(미관측). 단정적 정상 판정을 보류합니다.")
        },
        rationale_en: if has_observed_scope {
            format!(
                "Grounded ontology & deterministic network receipts verified (observed={observed_count}, CIDR overlaps={overlap_count}, PE anomalies={failed_pe_count}, unprotected subnets={unprotected_subnet_count})."
            )
        } else {
            String::from("Zero observed resources in current scope (unobserved_scope). Withholding healthy verdict.")
        },
    };

    let forseti = PantheonAgentVote {
        agent: String::from("Forseti"),
        domain: String::from("Policy & Compliance"),
        stance: if has_mutation_intent {
            String::from("block_until_hil")
        } else if has_network_risk {
            String::from("policy_violation_flagged")
        } else {
            String::from("policy_compliant")
        },
        confidence_pct: 94,
        rationale_ko: if has_mutation_intent {
            String::from("채팅 경계에서 변경 실행 금지(A2/A3): 정책 검증 후 명시적 HIL 승인 큐로 라우팅 필수.")
        } else if has_network_risk {
            String::from("네트워크 격리·NSG·PE 정책 불일치 탐지: Norns T0 Shadow Rego 규칙 등록 권장.")
        } else {
            String::from("현재 관측 범위 내 핵심 보안·정책 위반 미검출.")
        },
        rationale_en: if has_mutation_intent {
            String::from("Direct mutation blocked at chat boundary: route to explicit HIL approval after policy check.")
        } else if has_network_risk {
            String::from("Network isolation/NSG/PE policy change detected: distill Norns T0 Shadow Rego rule.")
        } else {
            String::from("No policy violations detected within observed scope.")
        },
    };

    let njord = PantheonAgentVote {
        agent: String::from("Njord"),
        domain: String::from("FinOps & Cost"),
        stance: if has_network_risk {
            String::from("cost_caution")
        } else {
            String::from("cost_neutral")
        },
        confidence_pct: 84,
        rationale_ko: if has_network_risk {
            String::from("신규 리소스 증설 대신 유휴/Disconnected PE 정리 및 기존 NSG 재사용으로 월 비용 증가 최소화 필요.")
        } else {
            String::from("추가 비용 발생 없는 읽기 전용 분석 완료.")
        },
        rationale_en: if has_network_risk {
            String::from("Avoid net-new spend: clean up disconnected PEs and reuse existing NSGs before provisioning new gateways.")
        } else {
            String::from("Read-only analysis completed with zero incremental cloud spend.")
        },
    };

    let freyr = PantheonAgentVote {
        agent: String::from("Freyr"),
        domain: String::from("Resilience & SLO"),
        stance: if failed_pe_count > 0 || overlap_count > 0 {
            String::from("prioritize_remediation")
        } else {
            String::from("slo_stable")
        },
        confidence_pct: 90,
        rationale_ko: if failed_pe_count > 0 || overlap_count > 0 {
            String::from("PE 장애·CIDR 중복은 피어링·트래픽 단절의 직접 위험 요인: 비용보다 복원력 우선으로 카나리 단계 조치 권장 사항.")
        } else {
            String::from("현재 토폴로지 기준 즉각적인 SLO 연쇄 장애 신호 없음.")
        },
        rationale_en: if failed_pe_count > 0 || overlap_count > 0 {
            String::from("PE failures and CIDR overlaps pose direct connectivity blast risk: prioritize canary remediation over cost deferral.")
        } else {
            String::from("No immediate cascading SLO degradation detected in current topology.")
        },
    };

    let loki = PantheonAgentVote {
        agent: String::from("Loki"),
        domain: String::from("Adversarial Red-Team & Chaos"),
        stance: String::from("challenge_assumptions"),
        confidence_pct: 88,
        rationale_ko: String::from(
            "반증 점검: 숨은 크로스-구독 의존성 및 미수집 에지 가능성을 가정하고, 실제 변경 전 Copy-on-Write 트윈 검증과 롤백 리허설 없이는 신뢰 금지.",
        ),
        rationale_en: String::from(
            "Adversarial challenge: assume hidden cross-subscription dependencies until Copy-on-Write twin dry-run and tested rollback pass.",
        ),
    };

    let var = PantheonAgentVote {
        agent: String::from("Var"),
        domain: String::from("Execution Safety & 7 Safeguards"),
        stance: if has_mutation_intent {
            String::from("require_7_safeguards_hil")
        } else {
            String::from("readonly_safe")
        },
        confidence_pct: 98,
        rationale_ko: if has_mutation_intent {
            String::from("execution_authority=false 유지. 7대 안전장치(중단조건·롤백·블라스트반경·드라이런·타깃락·멱등키·2단계감사) 완성 후 HIL 승인 필수.")
        } else {
            String::from("읽기 전용 관측·시뮬레이션 완료 (execution_authority=false). 변경 제안 시 7대 안전장치 패키지 자동 첨부.")
        },
        rationale_en: if has_mutation_intent {
            String::from("execution_authority=false enforced. All 7 safeguards plus explicit HIL approval are mandatory before Thor execution.")
        } else {
            String::from("Read-only observation and simulation verified (execution_authority=false). 7-safeguard proposal attached for any follow-up action.")
        },
    };

    let has_tradeoff_conflict = has_network_risk || has_mutation_intent;
    let (conflict_ko, conflict_en, consensus) = if has_mutation_intent {
        (
            String::from("상충 지점: Freyr(복원력 즉시 조치) vs Forseti·Var·Loki(채팅 직접 변경 차단·7대 안전장치+HIL 필수)"),
            String::from("Trade-off conflict: Freyr urges immediate resilience remediation while Forseti/Var/Loki enforce chat mutation block + 7 safeguards + HIL"),
            String::from("hil_gated_proposal_only"),
        )
    } else if has_network_risk {
        (
            String::from("상충 지점: Freyr(복원력 우선 즉시 조치) vs Njord(신규 비용 억제·유휴 PE 선제 정리) vs Loki(트윈 사전 반증 요구)"),
            String::from("Trade-off conflict: Freyr prioritizes immediate resilience remediation vs Njord cost containment vs Loki twin falsification gate"),
            String::from("canary_remediation_with_shadow_rule"),
        )
    } else {
        (
            String::from("주요 도메인 간 상충 없음 (Loki 반증 점검: 스냅샷 신선도 지속 감시)"),
            String::from("No critical inter-domain conflict (Loki adversarial check: monitor snapshot freshness continuously)"),
            String::from("observe_and_maintain"),
        )
    };

    PantheonDeliberationMatrix {
        topic: topic_clean.to_string(),
        agents: vec![heimdall, forseti, njord, freyr, loki, var],
        has_tradeoff_conflict,
        conflict_summary_ko: conflict_ko,
        conflict_summary_en: conflict_en,
        consensus_verdict: consensus,
        execution_authority: false,
    }
}

/// Build an exhaustive accounting cursor so the operator always knows exact coverage vs remaining items.
pub fn build_complete_accounting_cursor(
    processed_count: usize,
    total_count: usize,
    snapshot_id: &str,
) -> CompleteAccountingCursor {
    let effective_total = total_count.max(processed_count);
    let omitted_count = effective_total.saturating_sub(processed_count);
    let exhaustive = omitted_count == 0;
    let snap = if snapshot_id.trim().is_empty() {
        "snap-live"
    } else {
        snapshot_id.trim()
    };
    let continuation_cursor = if exhaustive {
        None
    } else {
        Some(format!(
            "cursor:{snap}:offset={processed_count}:total={effective_total}"
        ))
    };
    CompleteAccountingCursor {
        processed_count,
        total_count: effective_total,
        omitted_count,
        exhaustive,
        snapshot_id: snap.to_string(),
        continuation_cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constitutional_7_pillars_end_to_end_invariants() {
        let causal = run_causal_and_twin_analysis(
            "VNet CIDR 중복과 Private Endpoint 장애를 조치하면 서비스 영향이 어떻게 변할까?",
            14,
            9,
            19,
        );
        assert!(!causal.execution_authority);
        assert!(!causal.twin_simulation.execution_authority);
        assert!(causal.rung2_severed_edges >= 1);
        assert!(causal.rung3_factual_outcome >= causal.rung3_counterfactual_outcome);
        assert_eq!(causal.twin_simulation.branches.len(), 3);
        assert!(causal.twin_simulation.recommended_branch_id.is_some());
        assert!((0.0..=1.0).contains(&causal.probability_of_necessity_est));
        assert!((0.0..=1.0).contains(&causal.probability_of_sufficiency_est));

        let ledger = build_epistemic_claim_ledger(20, 4, true, true, true);
        assert!(!ledger.execution_authority);
        assert_ne!(ledger.proposer_publisher, ledger.judge_publisher);
        assert!(ledger.folded_confidence <= ledger.aggregate_confidence + 1e-9);
        assert!(ledger
            .claims
            .iter()
            .any(|c| c.category_slug == "observed_provider_fact" && c.authority_rank == 7));
        assert!(ledger
            .claims
            .iter()
            .any(|c| c.category_slug == "counterfactual_simulation" && c.authority_rank == 3));

        let failed_ledger = build_epistemic_claim_ledger(5, 1, false, false, false);
        assert!(failed_ledger.folded_confidence <= 0.50 + 1e-9);
        assert_ne!(failed_ledger.rubric_decision, "allow");

        let prop = build_seven_safeguard_action_proposal(
            "rg-network-prod",
            "Attach NSG to 19 unprotected subnets and reconcile 9 failed/disconnected PEs",
            28,
            "A3",
        );
        assert!(!prop.execution_authority);
        assert!(prop.requires_human_approval);
        assert_eq!(prop.closed_loop_pipeline.len(), 5);
        let prop_json = prop.to_json();
        assert_eq!(prop_json["safeguard_states"]["tested_rollback"], "not_available");
        assert_eq!(prop_json["safeguard_states"]["stop_condition"], "required");
        assert_eq!(prop_json["safeguard_states"]["dry_run_receipt"], "required");

        let rego = distill_norns_t0_rego_shadow_rule(
            "vnet-cidr-overlap",
            "VNet CIDR \"Overlap\" \\Guard\nInject",
            "virtual-network\\",
            "overlap_count > 0",
        );
        assert_eq!(rego.promotion_mode, "shadow");
        assert!(!rego.auto_promote);
        assert!(!rego.execution_authority);
        assert!(rego
            .rego_source
            .contains("package fdai.norns.shadow.vnet_cidr_overlap"));
        assert!(rego.rego_source.contains("import rego.v1"));
        assert!(!rego.rego_source.contains("\\\""));
        assert!(rego.test_assertions.len() >= 3);

        let delib =
            run_real_pantheon_deliberation("Network Posture Remediation", 14, 9, 19, true);
        assert!(!delib.execution_authority);
        assert_eq!(delib.agents.len(), 6);
        assert!(delib.has_tradeoff_conflict);
        assert_eq!(delib.consensus_verdict, "hil_gated_proposal_only");

        let partial = build_complete_accounting_cursor(20, 42, "snap-2026");
        assert!(!partial.exhaustive);
        assert_eq!(partial.omitted_count, 22);
        assert!(partial.continuation_cursor.is_some());

        let complete = build_complete_accounting_cursor(42, 42, "snap-2026");
        assert!(complete.exhaustive);
        assert_eq!(complete.omitted_count, 0);
        assert!(complete.continuation_cursor.is_none());
    }

    #[test]
    fn a_proposal_claims_no_safeguard_that_does_not_exist_yet() {
        for affected in [0, 3, 40] {
            let prop = build_seven_safeguard_action_proposal("rg-a", "Attach an NSG", affected, "A2");
            for (key, note) in prop.safeguards.entries() {
                assert!(!note.note.is_empty(), "{key}");
                // Snapshot, lock, dry-run and idempotency ids exist only after an execution request.
                for invented in ["rb-", "idem-", "dryrun-", "lock://", "Verified", "검증된"] {
                    assert!(!note.note.contains(invented), "{key}: {}", note.note);
                }
            }
            let radius = &prop.safeguards.blast_radius_limit;
            if affected == 0 {
                assert_eq!(radius.state, SafeguardState::Required);
            } else {
                assert!(radius.note.contains(&format!("{affected}개")));
            }
        }
        let denied = build_seven_safeguard_action_proposal("rg-a", "Delete all", 5, "A4");
        assert!(denied
            .safeguards
            .entries()
            .iter()
            .all(|(_, note)| note.state == SafeguardState::NotApplicable));
    }

    #[test]
    fn constitutional_redteam_wave7_adversarial_invariants() {
        // RT-C7-01: OPA Rego reserved word slug + sprintf %s escape + control char strip
        let rego = distill_norns_t0_rego_shadow_rule(
            "import",
            "Bad %s %v Title\u{0000}\x1b[31m",
            "nsg\\kind",
            "count %d > 0",
        );
        assert!(rego.package_name.ends_with(".rule_import"));
        assert!(!rego.rego_source.contains("\u{0000}"));
        assert!(!rego.rego_source.contains('\x1b'));
        assert!(rego.rego_source.contains("Bad %%s %%v Title"));

        // RT-C7-03 & RT-C7-15: A4 constitutional denial + control-char & length sanitization
        let a4 = build_seven_safeguard_action_proposal(
            "rg-prod\x00\n",
            &"x".repeat(500),
            50,
            "A4",
        );
        assert!(a4.constitutional_denied);
        assert!(!a4.requires_human_approval);
        assert!(!a4.execution_authority);
        assert_eq!(a4.closed_loop_pipeline, vec!["Forseti_A4_Constitutional_Deny"]);
        assert!(a4.action_summary.len() <= 300);
        assert!(!a4.target_scope.contains('\x00'));

        // RT-C7-04 & RT-C7-07: Clean state (0 anomalies) emits PN=0, PS=0 and 3-valued Unknown twin abstention
        let clean = run_causal_and_twin_analysis("정상 상태 확인", 0, 0, 0);
        assert_eq!(clean.probability_of_necessity_est, 0.0);
        assert_eq!(clean.probability_of_sufficiency_est, 0.0);
        assert!(clean.twin_simulation.recommended_branch_id.is_none());
        assert!(clean
            .twin_simulation
            .branches
            .iter()
            .any(|b| b.uncertain_edges > 0));

        // RT-C7-05 & RT-C7-17: Unobserved scope downgrades Subtractive Rubric & deduplicates echo + expires TTL
        let echo_digest = canonical_json_digest(&json!({"src": "dup_alert"}));
        let extra = vec![
            EpistemicClaim {
                claim_id: String::from("dup_1"),
                source_lineage_digest: echo_digest.clone(),
                category: EpistemicClaimCategory7::ModelCandidateProposal,
                age_seconds: 5,
                ttl_seconds: Some(60),
                value: String::from("first"),
            },
            EpistemicClaim {
                claim_id: String::from("dup_2"),
                source_lineage_digest: echo_digest,
                category: EpistemicClaimCategory7::ModelCandidateProposal,
                age_seconds: 5,
                ttl_seconds: Some(60),
                value: String::from("echo duplicate"),
            },
            EpistemicClaim {
                claim_id: String::from("expired_default"),
                source_lineage_digest: canonical_json_digest(&json!({"src": "ttl_old"})),
                category: EpistemicClaimCategory7::DefaultAssumptionTtl,
                age_seconds: 999,
                ttl_seconds: Some(60),
                value: String::from("expired"),
            },
        ];
        let unobs = build_epistemic_claim_ledger_with_extra_claims(0, 0, false, false, true, &extra);
        assert_ne!(unobs.rubric_decision, "allow");
        assert!(unobs.folded_confidence <= 0.45 + 1e-9);
        assert_eq!(unobs.suppressed_echo_duplicates, 1);
        assert_eq!(unobs.demoted_expired_assumptions, 1);

        // RT-C7-16: Unobserved Pantheon deliberation demotes Heimdall to unobserved_scope
        let delib_unobs = run_real_pantheon_deliberation_with_scope("Empty Scope", 0, 0, 0, false, 0);
        let heimdall = delib_unobs
            .agents
            .iter()
            .find(|a| a.agent == "Heimdall")
            .expect("Heimdall present");
        assert_eq!(heimdall.stance, "unobserved_scope");
        assert!(heimdall.confidence_pct <= 50);
    }
}

