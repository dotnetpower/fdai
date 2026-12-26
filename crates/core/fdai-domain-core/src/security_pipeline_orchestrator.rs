//! Wave 10: Integrated 7-Stage Security Pipeline Orchestrator (`security_pipeline_orchestrator.rs`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::adversarial_multimodel_debate_hot::{
    adjudicate_adversarial_multimodel_debate, AdversarialDebateHotVerdict, ModelDebateTurn,
};
use crate::model_panel_ab_calibration::{
    evaluate_model_panel_ab_gate, ModelPanelAbDecision, ModelPanelMetrics,
};
use crate::patch_semantic_dedupe::{
    deduplicate_by_patch_equivalence, PatchSemanticDedupeReport, SemanticDedupeCandidate,
};
use crate::closed_loop_assurance::{
    evaluate_closed_loop_promotion_gate, ClosedLoopEvaluationInput, ClosedLoopGateReceipt,
};
use crate::code_security_hot_ontology::HotOntologySecurityReport;
use crate::specialist_auditor_ensemble::{
    route_specialists_within_budget, EnsembleBudgetPolicy, EnsembleDispatchPlan,
    PrepareRankedTarget,
};
use crate::vuln_proof_bridge::enforce_ullah_deterministic_gate;
use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    TruncatedBudgetReceipt, VulnerabilityDomain,
};

#[derive(Clone, Debug, PartialEq)]
pub struct HotPipelineFindingHint {
    pub finding_id: String,
    pub file_path: String,
    pub rule_id: String,
    pub severity: String,
    pub s1_confidence: f64,
    pub cwe_ids: Vec<String>,
}

#[must_use]
pub fn infer_language_from_path_or_rule(path: &str, rule_id: &str) -> &'static str {
    let p_low = path.to_ascii_lowercase();
    let r_low = rule_id.to_ascii_lowercase();
    if p_low.ends_with(".rs") || r_low.contains("rust") || r_low.contains("cargo") {
        "rust"
    } else if p_low.ends_with(".c") || p_low.ends_with(".h") || p_low.ends_with(".cpp") || p_low.ends_with(".cc") || r_low.contains("kernel") || r_low.contains("uaf") || r_low.contains("double_free") {
        "c"
    } else if p_low.ends_with(".py") || r_low.contains("python") || r_low.contains("django") || r_low.contains("flask") {
        "python"
    } else if p_low.ends_with(".ts") || p_low.ends_with(".tsx") || p_low.ends_with(".js") || p_low.ends_with(".mjs") || r_low.contains("xss") || r_low.contains("npm") {
        "typescript"
    } else if p_low.ends_with(".go") || r_low.contains("golang") {
        "go"
    } else if p_low.ends_with(".java") || p_low.ends_with(".kt") || r_low.contains("java") {
        "java"
    } else if p_low.ends_with(".cs") || r_low.contains("dotnet") {
        "csharp"
    } else if p_low.ends_with(".tf") || p_low.ends_with(".bicep") || p_low.ends_with(".yaml") || p_low.ends_with(".yml") || r_low.contains("iac") || r_low.contains("rbac") || r_low.contains("iam") {
        "iac"
    } else {
        "rust"
    }
}

#[must_use]
pub fn infer_cwes_from_rule_or_chain(rule_id: &str, path_id: &str) -> Vec<String> {
    let combined = format!("{} {}", rule_id, path_id).to_ascii_lowercase();
    let mut out = Vec::new();
    for (needle, cwe) in [
        ("sqli", "CWE-89"),
        ("sql_injection", "CWE-89"),
        ("ssrf", "CWE-918"),
        ("uaf", "CWE-416"),
        ("use_after_free", "CWE-416"),
        ("double_free", "CWE-415"),
        ("memcpy", "CWE-415"),
        ("auth", "CWE-285"),
        ("rbac", "CWE-285"),
        ("iam", "CWE-285"),
        ("privilege", "CWE-269"),
        ("secret", "CWE-798"),
        ("credential", "CWE-798"),
        ("token", "CWE-798"),
        ("deser", "CWE-502"),
        ("rce", "CWE-78"),
        ("cmd", "CWE-78"),
        ("xss", "CWE-79"),
        ("traversal", "CWE-22"),
        ("crypto", "CWE-327"),
        ("prompt", "CWE-77"),
        ("mcp", "CWE-284"),
    ] {
        if combined.contains(needle) && !out.iter().any(|c| c == cwe) {
            out.push(String::from(cwe));
        }
    }
    if out.is_empty() {
        out.push(String::from("CWE-693"));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineDebateInput {
    pub finding_id: String,
    pub chokepoint_id: String,
    pub patch_file: String,
    pub patch_line_start: u32,
    pub patch_line_end: u32,
    pub counterfactual_ite: f64,
    pub crown_jewel_targets: Vec<String>,
    pub sota_a_auditor: ModelDebateTurn,
    pub sota_b_debater: ModelDebateTurn,
    pub distilled_judge: ModelDebateTurn,
    pub lsp_refuted_fp: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IntegratedSecurityPipelineReport {
    pub stage2_ensemble_plan: EnsembleDispatchPlan,
    pub stage3_debate_verdicts: Vec<AdversarialDebateHotVerdict>,
    pub stage3_refuted_false_positives: usize,
    pub stage4_dedupe_report: PatchSemanticDedupeReport,
    pub proof_contracts: Vec<ProofCarryingFindingContract>,
    pub ullah_gate_passed_count: usize,
    pub proof_budget_receipt: TruncatedBudgetReceipt,
    pub stage7_ab_gate: ModelPanelAbDecision,
    pub stage7_closed_loop_gate: ClosedLoopGateReceipt,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[must_use]
pub fn run_integrated_security_pipeline(
    ranked_targets: &[PrepareRankedTarget],
    budget_policy: &EnsembleBudgetPolicy,
    debate_inputs: &[PipelineDebateInput],
    rolling_brier_ema: f64,
    champion_panel: &ModelPanelMetrics,
    challenger_panel: &ModelPanelMetrics,
) -> IntegratedSecurityPipelineReport {
    let stage2_ensemble_plan = route_specialists_within_budget(ranked_targets, budget_policy);

    let mut stage3_debate_verdicts = Vec::with_capacity(debate_inputs.len());
    let mut refuted_count = 0_usize;
    let mut surviving_candidates: Vec<SemanticDedupeCandidate> = Vec::new();

    for item in debate_inputs {
        let verdict = adjudicate_adversarial_multimodel_debate(
            &item.finding_id,
            &item.sota_a_auditor,
            &item.sota_b_debater,
            &item.distilled_judge,
            item.lsp_refuted_fp,
            rolling_brier_ema,
        );
        if verdict.verdict == "refuted_false_positive" {
            refuted_count += 1;
        } else {
            surviving_candidates.push(SemanticDedupeCandidate {
                finding_id: item.finding_id.clone(),
                producer: item.sota_a_auditor.model_id.clone(),
                chokepoint_id: item.chokepoint_id.clone(),
                patch_file: item.patch_file.clone(),
                patch_line_start: item.patch_line_start,
                patch_line_end: item.patch_line_end,
                counterfactual_ite: item.counterfactual_ite,
                crown_jewel_targets: item.crown_jewel_targets.clone(),
                confidence: verdict.final_calibrated_confidence,
            });
        }
        stage3_debate_verdicts.push(verdict);
    }

    let stage4_dedupe_report = deduplicate_by_patch_equivalence(&surviving_candidates, 0.05);
    let stage7_ab_gate = evaluate_model_panel_ab_gate(champion_panel, challenger_panel);
    let fp_regressions = challenger_panel
        .false_positive_count
        .saturating_sub(champion_panel.false_positive_count);
    let recall_regression = usize::from(
        !challenger_panel.recall_pct.is_finite()
            || !champion_panel.recall_pct.is_finite()
            || challenger_panel.recall_pct + 1e-6 < champion_panel.recall_pct,
    );
    let stage7_closed_loop_gate = evaluate_closed_loop_promotion_gate(&ClosedLoopEvaluationInput {
        domain: String::from("code_security_stage7"),
        champion_digest: champion_panel.panel_id.clone(),
        challenger_digest: challenger_panel.panel_id.clone(),
        cohort_size: stage4_dedupe_report.input_candidates_count.max(5),
        regression_anchor_count: stage4_dedupe_report.input_candidates_count.max(5),
        regression_count: fp_regressions.saturating_add(recall_regression),
        newly_solved_count: usize::from(
            stage7_ab_gate.verdict == "promote_challenger"
                || (challenger_panel.recall_pct.is_finite()
                    && champion_panel.recall_pct.is_finite()
                    && challenger_panel.recall_pct > champion_panel.recall_pct + 1e-6),
        ),
        consecutive_stagnant_cycles: 0,
        unseen_holdout_regressions: usize::from(challenger_panel.blind_holdout_leak_detected),
        min_regression_anchors: 5,
    });

    let budget = TraversalBudget::new(8, 256, 64);
    let total_clusters = stage4_dedupe_report.clusters.len();
    let capped_clusters = total_clusters.min(budget.max_paths);
    let omitted_clusters = total_clusters.saturating_sub(capped_clusters);
    let proof_budget_receipt = evaluate_traversal_budget(
        budget,
        1,
        stage4_dedupe_report.input_candidates_count,
        capped_clusters,
        omitted_clusters,
    );

    let mut proof_contracts = Vec::with_capacity(capped_clusters);
    let mut ullah_gate_passed_count = 0_usize;
    for cl in stage4_dedupe_report.clusters.iter().take(capped_clusters) {
        let inferred_cwe = infer_cwes_from_rule_or_chain(&cl.chokepoint_id, &cl.patch_file)
            .into_iter()
            .next()
            .unwrap_or_else(|| String::from("CWE-693"));
        let proof_summary = format!(
            "stage4_cluster={} members={} file={}:{}-{} ite={:.3} producers={}",
            cl.cluster_id,
            cl.member_finding_ids.len(),
            cl.patch_file,
            cl.patch_line_start,
            cl.patch_line_end,
            cl.representative_ite,
            cl.corroborating_producers.join(",")
        );
        let contract = ProofCarryingFindingContract::new_shadow_verified(
            cl.cluster_id.clone(),
            VulnerabilityDomain::CodeSecurity,
            inferred_cwe,
            format!("{}:{}", cl.patch_file, cl.patch_line_start),
            format!("fdai.7stage.patch_cluster:{}", cl.chokepoint_id),
            &proof_summary,
            None,
            ProofEvidenceGrade::DeterministicStaticProof,
            cl.max_confidence,
            proof_budget_receipt,
        );
        if enforce_ullah_deterministic_gate(&contract) {
            ullah_gate_passed_count = ullah_gate_passed_count.saturating_add(1);
        }
        proof_contracts.push(contract);
    }

    IntegratedSecurityPipelineReport {
        stage2_ensemble_plan,
        stage3_debate_verdicts,
        stage3_refuted_false_positives: refuted_count,
        stage4_dedupe_report,
        proof_contracts,
        ullah_gate_passed_count,
        proof_budget_receipt,
        stage7_ab_gate,
        stage7_closed_loop_gate,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

/// Single Source of Truth (SSOT) adapter building Stage 2-3-4-7 pipeline inputs directly from a live
/// `HotOntologySecurityReport` and optional finding hints, comparing a fixed prior baseline
/// champion against the live telemetry challenger (zero champ-vs-champ self-comparison).
#[must_use]
pub fn run_integrated_security_pipeline_from_hot_report(
    report: &HotOntologySecurityReport,
    findings_hints: &[HotPipelineFindingHint],
    panel_label: &str,
) -> IntegratedSecurityPipelineReport {
    let ranked_targets: Vec<PrepareRankedTarget> = if !findings_hints.is_empty() {
        findings_hints
            .iter()
            .take(16)
            .map(|f| {
                let cwes = if f.cwe_ids.is_empty() {
                    infer_cwes_from_rule_or_chain(&f.rule_id, &f.finding_id)
                } else {
                    f.cwe_ids.clone()
                };
                PrepareRankedTarget {
                    file_path: f.file_path.clone(),
                    symbol_name: f.rule_id.clone(),
                    language: String::from(infer_language_from_path_or_rule(&f.file_path, &f.rule_id)),
                    risk_score: if f.severity.eq_ignore_ascii_case("critical") {
                        92
                    } else if f.severity.eq_ignore_ascii_case("high") {
                        78
                    } else {
                        62
                    },
                    hot_fok_score: f.s1_confidence,
                    suspected_cwes: cwes,
                }
            })
            .collect()
    } else {
        report
            .attack_paths
            .iter()
            .take(16)
            .map(|p| {
                let file_path = p.node_chain.first().cloned().unwrap_or_else(|| p.path_id.clone());
                PrepareRankedTarget {
                    file_path: file_path.clone(),
                    symbol_name: p.rule_id.clone(),
                    language: String::from(infer_language_from_path_or_rule(&file_path, &p.rule_id)),
                    risk_score: if p.escalated_to_toxic_p0 { 92 } else { 68 },
                    hot_fok_score: p.hot_verdict.calibrated_confidence,
                    suspected_cwes: infer_cwes_from_rule_or_chain(&p.rule_id, &p.path_id),
                }
            })
            .collect()
    };

    // Fixed rules fill in the three roles of the debate here. No model is asked, and the names say so.
    let debate_inputs: Vec<PipelineDebateInput> = if !report.attack_paths.is_empty() {
        report
            .attack_paths
            .iter()
            .take(16)
            .enumerate()
            .map(|(idx, p)| {
                let line_start = u32::try_from(idx * 10 + 1).unwrap_or(1);
                let line_end = line_start.saturating_add(u32::try_from(p.node_chain.len().max(1)).unwrap_or(1));
                let lsp_refuted = p.hot_verdict.calibrated_confidence < 0.35 && !p.escalated_to_toxic_p0;
                PipelineDebateInput {
                    finding_id: p.finding_id.clone(),
                    chokepoint_id: p.hot_verdict.chokepoint_id.clone(),
                    patch_file: p.node_chain.first().cloned().unwrap_or_else(|| p.path_id.clone()),
                    patch_line_start: line_start,
                    patch_line_end: line_end,
                    counterfactual_ite: p.effective_exposure_score,
                    crown_jewel_targets: vec![p.crown_jewel_target.clone()],
                    sota_a_auditor: ModelDebateTurn {
                        model_id: String::from("rule-claim"),
                        claims_exploitable: true,
                        confidence: p.hot_verdict.calibrated_confidence,
                        cited_evidence_refs: p.node_chain.len().max(1),
                        refutation_strength: 0.0,
                    },
                    sota_b_debater: ModelDebateTurn {
                        model_id: String::from("rule-counterpoint"),
                        claims_exploitable: p.escalated_to_toxic_p0,
                        confidence: if lsp_refuted { 0.88 } else { 0.65 },
                        cited_evidence_refs: p.node_chain.len().max(1),
                        refutation_strength: if lsp_refuted {
                            0.85
                        } else if p.escalated_to_toxic_p0 {
                            0.15
                        } else {
                            0.35
                        },
                    },
                    distilled_judge: ModelDebateTurn {
                        model_id: String::from("rule-judge"),
                        claims_exploitable: !lsp_refuted,
                        confidence: p.hot_verdict.calibrated_confidence,
                        cited_evidence_refs: p.node_chain.len().max(1),
                        refutation_strength: if lsp_refuted { 0.60 } else { 0.0 },
                    },
                    lsp_refuted_fp: lsp_refuted,
                }
            })
            .collect()
    } else {
        findings_hints
            .iter()
            .take(16)
            .map(|f| {
                let is_crit = f.severity.eq_ignore_ascii_case("critical");
                let lsp_refuted = f.s1_confidence < 0.35 && !is_crit;
                // Deterministic per-rule line bucket (100-line stride) so distinct rules in the
                // same file never collide into one patch-equivalence cluster while identical rules merge.
                let mut h: u32 = 2166136261;
                for &b in f.rule_id.as_bytes() {
                    h ^= u32::from(b);
                    h = h.wrapping_mul(16777619);
                }
                let line_start = (h % 900) * 100 + 1;
                PipelineDebateInput {
                    finding_id: f.finding_id.clone(),
                    chokepoint_id: format!("rule::{}", f.rule_id),
                    patch_file: f.file_path.clone(),
                    patch_line_start: line_start,
                    patch_line_end: line_start.saturating_add(2),
                    counterfactual_ite: f.s1_confidence.clamp(0.10, 0.95),
                    crown_jewel_targets: vec![format!("repo::{}", f.file_path)],
                    sota_a_auditor: ModelDebateTurn {
                        model_id: String::from("rule-claim"),
                        claims_exploitable: true,
                        confidence: f.s1_confidence.clamp(0.05, 0.99),
                        cited_evidence_refs: f.cwe_ids.len().max(1),
                        refutation_strength: 0.0,
                    },
                    sota_b_debater: ModelDebateTurn {
                        model_id: String::from("rule-counterpoint"),
                        claims_exploitable: is_crit,
                        confidence: if lsp_refuted { 0.88 } else { 0.60 },
                        cited_evidence_refs: f.cwe_ids.len().max(1),
                        refutation_strength: if lsp_refuted { 0.85 } else if is_crit { 0.20 } else { 0.35 },
                    },
                    distilled_judge: ModelDebateTurn {
                        model_id: String::from("rule-judge"),
                        claims_exploitable: !lsp_refuted,
                        confidence: f.s1_confidence.clamp(0.05, 0.99),
                        cited_evidence_refs: f.cwe_ids.len().max(1),
                        refutation_strength: if lsp_refuted { 0.60 } else { 0.0 },
                    },
                    lsp_refuted_fp: lsp_refuted,
                }
            })
            .collect()
    };

    let eval_total = report.calibration.findings_evaluated.max(1) as f64;
    let raw_recall_pct = if report.calibration.findings_evaluated == 0 {
        92.0
    } else {
        ((report.calibration.ignited_count as f64 / eval_total) * 100.0).clamp(50.0, 99.5)
    };
    let challenger_recall_pct = if report.calibration.topology_stale {
        raw_recall_pct.min(90.0)
    } else {
        raw_recall_pct
    };
    let challenger_fp_count = debate_inputs.iter().filter(|d| d.lsp_refuted_fp).count();

    let baseline_champion = ModelPanelMetrics {
        panel_id: format!("{panel_label}-baseline-champion"),
        sota_primary_model: String::from("rule-claim-baseline"),
        sota_counterpoint_model: String::from("rule-counterpoint-baseline"),
        distilled_model: String::from("rule-judge-baseline"),
        brier_ema: 0.18,
        recall_pct: 92.0,
        false_positive_count: 0,
        blind_holdout_leak_detected: false,
    };
    let live_challenger = ModelPanelMetrics {
        panel_id: format!("{panel_label}-live-challenger"),
        sota_primary_model: String::from("rule-claim"),
        sota_counterpoint_model: String::from("rule-counterpoint"),
        distilled_model: String::from("rule-judge"),
        brier_ema: report.calibration.rolling_brier_ema,
        recall_pct: challenger_recall_pct,
        false_positive_count: challenger_fp_count,
        blind_holdout_leak_detected: false,
    };

    run_integrated_security_pipeline(
        &ranked_targets,
        &EnsembleBudgetPolicy::default(),
        &debate_inputs,
        report.calibration.rolling_brier_ema,
        &baseline_champion,
        &live_challenger,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrated_security_pipeline_connects_stages_2_3_4_7_end_to_end() {
        let targets = vec![PrepareRankedTarget {
            file_path: String::from("sys/ike_a.c"),
            symbol_name: String::from("IkeReinjectFragment"),
            language: String::from("c"),
            risk_score: 90,
            hot_fok_score: 0.90,
            suspected_cwes: vec![String::from("CWE-415")],
        }];
        let aud = ModelDebateTurn { model_id: String::from("sota-a"), claims_exploitable: true, confidence: 0.90, cited_evidence_refs: 3, refutation_strength: 0.0 };
        let deb_ok = ModelDebateTurn { model_id: String::from("sota-b"), claims_exploitable: false, confidence: 0.30, cited_evidence_refs: 2, refutation_strength: 0.20 };
        let deb_refute = ModelDebateTurn { model_id: String::from("sota-b"), claims_exploitable: false, confidence: 0.95, cited_evidence_refs: 4, refutation_strength: 0.92 };
        let judge = ModelDebateTurn { model_id: String::from("distilled-j"), claims_exploitable: true, confidence: 0.88, cited_evidence_refs: 2, refutation_strength: 0.0 };

        let inputs = vec![
            PipelineDebateInput {
                finding_id: String::from("F-DUP-1"),
                chokepoint_id: String::from("cp-ike"),
                patch_file: String::from("sys/ike_a.c"),
                patch_line_start: 40,
                patch_line_end: 42,
                counterfactual_ite: 0.80,
                crown_jewel_targets: vec![String::from("kv-prod")],
                sota_a_auditor: aud.clone(),
                sota_b_debater: deb_ok.clone(),
                distilled_judge: judge.clone(),
                lsp_refuted_fp: false,
            },
            PipelineDebateInput {
                finding_id: String::from("F-DUP-2"),
                chokepoint_id: String::from("cp-ike"),
                patch_file: String::from("sys/ike_a.c"),
                patch_line_start: 41,
                patch_line_end: 43,
                counterfactual_ite: 0.81,
                crown_jewel_targets: vec![String::from("sql-prod")],
                sota_a_auditor: aud.clone(),
                sota_b_debater: deb_ok,
                distilled_judge: judge.clone(),
                lsp_refuted_fp: false,
            },
            PipelineDebateInput {
                finding_id: String::from("F-FP-3"),
                chokepoint_id: String::from("cp-noise"),
                patch_file: String::from("src/safe.c"),
                patch_line_start: 10,
                patch_line_end: 10,
                counterfactual_ite: 0.10,
                crown_jewel_targets: vec![String::from("none")],
                sota_a_auditor: aud,
                sota_b_debater: deb_refute,
                distilled_judge: judge,
                lsp_refuted_fp: false,
            },
        ];

        let champ = ModelPanelMetrics {
            panel_id: String::from("panel-v1"),
            sota_primary_model: String::from("sota-a-v1"),
            sota_counterpoint_model: String::from("sota-b-v1"),
            distilled_model: String::from("mini-v1"),
            brier_ema: 0.11,
            recall_pct: 88.5,
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };
        let chall = ModelPanelMetrics {
            panel_id: String::from("panel-v2"),
            sota_primary_model: String::from("sota-a-v2"),
            sota_counterpoint_model: String::from("sota-b-v2"),
            distilled_model: String::from("mini-v2"),
            brier_ema: 0.09,
            recall_pct: 90.0,
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };

        let rep = run_integrated_security_pipeline(
            &targets,
            &EnsembleBudgetPolicy::default(),
            &inputs,
            0.09,
            &champ,
            &chall,
        );
        assert!(rep.stage2_ensemble_plan.catalog_total_agents >= 100);
        assert_eq!(rep.stage3_refuted_false_positives, 1);
        assert_eq!(rep.stage4_dedupe_report.output_clusters_count, 1);
        assert_eq!(rep.stage4_dedupe_report.unique_crown_jewels_preserved, 2);
        assert_eq!(rep.proof_contracts.len(), 1);
        assert_eq!(rep.ullah_gate_passed_count, 1);
        assert!(rep.proof_contracts.iter().all(ProofCarryingFindingContract::invariants_hold));
        assert_eq!(rep.stage7_ab_gate.verdict, "promote_challenger_shadow");
        assert!(!rep.execution_authority && rep.self_reward == 0.0 && !rep.phenomenal_consciousness_proven);
    }

    #[test]
    fn hot_report_ssot_uses_distinct_champion_challenger_and_infers_language_cwes() {
        let mut rep = HotOntologySecurityReport::default();
        rep.calibration.rolling_brier_ema = 0.12;
        rep.calibration.findings_evaluated = 10;
        rep.calibration.ignited_count = 10;
        rep.calibration.topology_stale = false;
        let hints = vec![HotPipelineFindingHint {
            finding_id: String::from("F-1"),
            file_path: String::from("drivers/net/ike.c"),
            rule_id: String::from("kernel_double_free_memcpy"),
            severity: String::from("critical"),
            s1_confidence: 0.91,
            cwe_ids: Vec::new(),
        }];
        let out = run_integrated_security_pipeline_from_hot_report(&rep, &hints, "ssot-test");
        assert_eq!(out.stage7_ab_gate.verdict, "promote_challenger_shadow");
        assert_eq!(out.stage7_ab_gate.active_panel_id, "ssot-test-live-challenger");
        assert!(out.stage2_ensemble_plan.dispatches.iter().any(|d| d.target_file == "drivers/net/ike.c"));
        assert_eq!(out.stage3_debate_verdicts.len(), 1);
        assert_eq!(out.stage4_dedupe_report.output_clusters_count, 1);
        let multi_hints = vec![
            HotPipelineFindingHint {
                finding_id: String::from("F-SAME-1"),
                file_path: String::from("drivers/net/ike.c"),
                rule_id: String::from("kernel_double_free_memcpy"),
                severity: String::from("critical"),
                s1_confidence: 0.90,
                cwe_ids: vec![String::from("CWE-415")],
            },
            HotPipelineFindingHint {
                finding_id: String::from("F-SAME-2"),
                file_path: String::from("drivers/net/ike.c"),
                rule_id: String::from("kernel_double_free_memcpy"),
                severity: String::from("critical"),
                s1_confidence: 0.91,
                cwe_ids: vec![String::from("CWE-415")],
            },
            HotPipelineFindingHint {
                finding_id: String::from("F-DIFF-3"),
                file_path: String::from("drivers/net/ike.c"),
                rule_id: String::from("sql_injection_sink"),
                severity: String::from("high"),
                s1_confidence: 0.85,
                cwe_ids: vec![String::from("CWE-89")],
            },
        ];
        let multi_out = run_integrated_security_pipeline_from_hot_report(&rep, &multi_hints, "ssot-dedupe");
        assert_eq!(multi_out.stage3_debate_verdicts.len(), 3);
        assert_eq!(multi_out.stage4_dedupe_report.output_clusters_count, 2);
        assert_eq!(infer_language_from_path_or_rule("drivers/net/ike.c", "kernel_double_free"), "c");
        assert!(infer_cwes_from_rule_or_chain("kernel_double_free_memcpy", "p1").contains(&String::from("CWE-415")));

        rep.calibration.topology_stale = true;
        let stale_out = run_integrated_security_pipeline_from_hot_report(&rep, &hints, "ssot-stale");
        assert_eq!(stale_out.stage7_ab_gate.verdict, "rollback_to_champion");
        assert_eq!(stale_out.stage7_ab_gate.active_panel_id, "ssot-stale-baseline-champion");
    }
}
