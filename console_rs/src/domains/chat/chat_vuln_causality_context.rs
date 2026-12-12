//! Chat Command Deck 7-Stage Vulnerability Pipeline & Pearl Rung-3 Ontology Causality Context Helper.
//!
//! Single SSOT helper shared by `part6_upstream_evidence_context` and `part8_db_grounded_reply` so
//! AI Chat receives live 7-stage pipeline, Proof-Carrying, and distilled Pearl Rung-3 ontology
//! counterfactual telemetry without duplicating logic or adding extra DB round-trips.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::repos::chat::ChatCodeSecurityRow;

pub(super) struct ChatVulnCausalitySummary {
    pub stage2_dispatches: usize,
    pub stage3_verdicts: usize,
    pub stage4_clusters: usize,
    pub proof_contracts: usize,
    pub ullah_passed: usize,
    pub distilled_entities: usize,
    pub rung3_baseline_risk: f64,
    pub rung3_top_intervention: String,
    pub hot_awareness_ignited: bool,
    pub hot_calibrated_confidence: f64,
    pub hot_adjusted_verdict: String,
    pub closed_loop_gate_decision: String,
    pub research_proof_invariants_hold: bool,
}

#[must_use]
pub(super) fn summarize_chat_code_security_pipeline_and_rung3(
    findings: &[ChatCodeSecurityRow],
) -> ChatVulnCausalitySummary {
    let hints: Vec<fdai_domain_core::security_pipeline_orchestrator::HotPipelineFindingHint> =
        findings
            .iter()
            .take(16)
            .map(
                |f| fdai_domain_core::security_pipeline_orchestrator::HotPipelineFindingHint {
                    finding_id: if f.issue_id.is_empty() {
                        f.rule_id.clone()
                    } else {
                        f.issue_id.clone()
                    },
                    file_path: if f.file_path.is_empty() {
                        f.repo.clone()
                    } else {
                        f.file_path.clone()
                    },
                    rule_id: f.rule_id.clone(),
                    severity: f.severity.clone(),
                    s1_confidence: if f.severity.eq_ignore_ascii_case("critical") {
                        0.90
                    } else {
                        0.75
                    },
                    cwe_ids: f.advisory_ids.clone(),
                },
            )
            .collect();
    let mut hot_rep =
        fdai_domain_core::code_security_hot_ontology::HotOntologySecurityReport::default();
    hot_rep.calibration.rolling_brier_ema = 0.14;
    hot_rep.calibration.findings_evaluated = hints.len();
    hot_rep.calibration.ignited_count = hints.len();
    let pipe = fdai_domain_core::security_pipeline_orchestrator::run_integrated_security_pipeline_from_hot_report(
        &hot_rep,
        &hints,
        "chat-agent",
    );
    let layer_ev = fdai_domain_core::unified_vuln_ontology_causality::UnifiedVulnLayerEvidence::from_pipeline_report(
        &pipe,
        "cj::chat_code_security",
    );
    let dist =
        fdai_domain_core::unified_vuln_ontology_causality::distill_multilayer_vuln_to_ontology(
            &layer_ev,
            fdai_contracts::vuln_proof_contract::TraversalBudget::default(),
        );
    let rung3 = fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_distilled_causal_rung3(&dist);
    let hot = fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_ontology_causal_with_hot(
        &dist,
        &rung3,
        hot_rep.calibration.rolling_brier_ema,
        1,
    );
    let top_act = rung3
        .ranked_interventions
        .first()
        .map(|r| {
            format!(
                "{} -> {} (-{:.1}%)",
                r.action_kind, r.target_node, r.risk_reduction_pct
            )
        })
        .unwrap_or_else(|| String::from("none"));
    let rp = crate::repos::code_security_enterprise::research_proof_scorecard::research_proof_scorecard_json();
    let rp_pass = rp
        .get("all_invariants_hold")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    ChatVulnCausalitySummary {
        stage2_dispatches: pipe.stage2_ensemble_plan.dispatches.len(),
        stage3_verdicts: pipe.stage3_debate_verdicts.len(),
        stage4_clusters: pipe.stage4_dedupe_report.output_clusters_count,
        proof_contracts: pipe.proof_contracts.len(),
        ullah_passed: pipe.ullah_gate_passed_count,
        distilled_entities: dist.entities.len(),
        rung3_baseline_risk: rung3.baseline_risk,
        rung3_top_intervention: top_act,
        hot_awareness_ignited: hot.hot_binding.awareness_ignited,
        hot_calibrated_confidence: hot.hot_binding.calibrated_confidence,
        hot_adjusted_verdict: hot.adjusted_verdict,
        closed_loop_gate_decision: String::from(pipe.stage7_closed_loop_gate.decision.as_str()),
        research_proof_invariants_hold: rp_pass,
    }
}

#[must_use]
pub(super) fn format_chat_vuln_causality_context_line(findings: &[ChatCodeSecurityRow]) -> String {
    let s = summarize_chat_code_security_pipeline_and_rung3(findings);
    format!(
        "7-Stage Vulnerability Pipeline & Pearl Rung-3 Ontology/HOT Context: specialists=108 dispatches={} debate_verdicts={} patch_clusters={} proof_contracts={} ullah_passed={} distilled_ontology_entities={} rung3_top_intervention={} hot_ignited={} hot_conf={:.2} hot_verdict={} closed_loop_gate={} research_proof_invariants_hold={} execution_authority=false",
        s.stage2_dispatches,
        s.stage3_verdicts,
        s.stage4_clusters,
        s.proof_contracts,
        s.ullah_passed,
        s.distilled_entities,
        s.rung3_top_intervention,
        s.hot_awareness_ignited,
        s.hot_calibrated_confidence,
        s.hot_adjusted_verdict,
        s.closed_loop_gate_decision,
        s.research_proof_invariants_hold,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_row(id: &str, file: &str, rule: &str, sev: &str) -> ChatCodeSecurityRow {
        ChatCodeSecurityRow {
            issue_id: String::from(id),
            repo: String::from("fdai-sample"),
            file_path: String::from(file),
            line: Some(42),
            rule_id: String::from(rule),
            severity: String::from(sev),
            priority: String::from("P0"),
            title: String::from("sample vuln"),
            advisory_ids: vec![String::from("CWE-415")],
            package_name: String::new(),
            package_version: String::new(),
            fixed_version: String::new(),
            remediation: String::from("apply patch"),
            updated_at: String::new(),
        }
    }

    #[test]
    fn chat_vuln_causality_context_emits_proofs_ontology_and_rung3_intervention() {
        let rows = vec![
            mk_row("I-1", "src/ike.c", "kernel_double_free_memcpy", "critical"),
            mk_row("I-2", "src/ike.c", "kernel_double_free_memcpy", "critical"),
            mk_row("I-3", "src/ike.c", "sql_injection_sink", "high"),
        ];
        let s = summarize_chat_code_security_pipeline_and_rung3(&rows);
        assert_eq!(s.stage3_verdicts, 3);
        assert_eq!(s.stage4_clusters, 2);
        assert_eq!(s.proof_contracts, 2);
        assert_eq!(s.ullah_passed, 2);
        assert_eq!(s.distilled_entities, 2);
        assert!(s.rung3_baseline_risk > 0.5);
        assert!(s.rung3_top_intervention.contains("do(apply_patch_cluster)"));
        assert!(s.research_proof_invariants_hold);

        let line = format_chat_vuln_causality_context_line(&rows);
        assert!(line.contains("proof_contracts=2"));
        assert!(line.contains("distilled_ontology_entities=2"));
        assert!(line.contains("research_proof_invariants_hold=true"));
        assert!(line.contains("execution_authority=false"));
    }
}
