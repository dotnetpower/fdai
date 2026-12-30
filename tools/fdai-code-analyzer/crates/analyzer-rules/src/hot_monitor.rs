// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: auto_healed
//! Zero-CVE Pure-Rust Higher-Order Thought (HOT) Metacognitive Evaluator for `fdai-code-analyzer`.
//!
//! Computes FoK (Feeling-of-Knowing), edge completeness, ToT (Tip-of-the-Tongue) adaptive sweep
//! guidance, S1->H2 recurrent convergence, and misrepresentation blocking per finding without any
//! external crate dependencies.
//!
//! Hard Constitutional Invariants:
//! - `execution_authority` is ALWAYS `false`.
//! - `self_reward` is ALWAYS `0.0`.
//! - `phenomenal_consciousness_proven` is ALWAYS `false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::sha256_hex;
use serde::{Deserialize, Serialize};

const IGNITION_THRESHOLD: f64 = 0.42;
const MISREP_DRIFT_LIMIT: f64 = 0.55;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FindingHotMeta {
    pub fok_score: f64,
    pub edge_completeness: f64,
    pub tot_active: bool,
    pub recommended_sweeps: u8,
    pub sweeps_executed: u8,
    #[serde(default)]
    pub tot_resweep_corroborated: bool,
    #[serde(default)]
    pub competing_sanitizer_detected: bool,
    pub recurrent_convergence: f64,
    pub awareness_ignited: bool,
    pub misrepresentation_blocked: bool,
    pub calibrated_confidence: f64,
    pub receipt_digest: String,
    /// Project Logos Core 6.0: Bipolar Epistemic Support (`1/sqrt(k)` lineage-damped).
    #[serde(default)]
    pub bipolar_support_damped: f64,
    /// Project Logos Core 6.0: Bipolar Epistemic Refutation (`1/sqrt(k)` lineage-damped).
    #[serde(default)]
    pub bipolar_refute_damped: f64,
    /// Net bipolar margin (`bipolar_support_damped - bipolar_refute_damped`).
    #[serde(default)]
    pub net_bipolar_margin: f64,
    /// Count of independent supporting causal lineages (`IFDS`, `SMT`, `Interval`, `PN`, `CrossFile`, `CWE`).
    #[serde(default)]
    pub distinct_support_lineages: u8,
    /// Count of independent refuting lineages (`Sanitizer`, `Confounder`, `BenignReceiver`, `LexicalOnly`).
    #[serde(default)]
    pub distinct_refute_lineages: u8,
    /// True when finding lacks formal/causal multi-hop proof so lexical certainty (`>=0.90`) is blocked.
    #[serde(default)]
    pub lexical_certain_blocked: bool,
    /// Pearl Probability of Necessity (`PN` from `do(Source := constant)`).
    #[serde(default)]
    pub causal_pn: f64,
    /// Pearl Probability of Sufficiency (`PS`).
    #[serde(default)]
    pub causal_ps: f64,
    /// `"verified_causal" | "correlated_unverified" | "spurious_confounded"`
    #[serde(default)]
    pub causal_verdict: String,
    /// Project Nous Core 7.0: True when grounded in `SecurityOntologyGraph` (`is_a` Pillar + `unless`).
    #[serde(default)]
    pub ontology_grounded: bool,
    /// Project Nous Core 7.0: True when finding participates in an ontology-synthesized compound attack chain.
    #[serde(default)]
    pub compound_chain_member: bool,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReportHotSummary {
    pub findings_evaluated: usize,
    pub ignited_count: usize,
    pub tot_triggered_count: usize,
    pub multi_sweep_findings: usize,
    pub misrepresentation_blocked_count: usize,
    pub avg_calibrated_confidence: f64,
    #[serde(default)]
    pub causal_verified_count: usize,
    #[serde(default)]
    pub spurious_confounded_count: usize,
    #[serde(default)]
    pub avg_causal_pn: f64,
    #[serde(default)]
    pub avg_bipolar_margin: f64,
    #[serde(default)]
    pub chokepoint_count: usize,
    #[serde(default)]
    pub chokepoint_compression_ratio: f64,
    #[serde(default)]
    pub ontology_cwe_coverage_pct: f64,
    #[serde(default)]
    pub compound_attack_chains_count: usize,
    #[serde(default)]
    pub lateral_prevention_gaps_count: usize,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[inline]
fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}

#[inline]
fn clamp01(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Evaluates a single static-analysis finding under FDAI's HOT S1->H2 binding contract.
/// When `tot_active` triggers (familiar rule/CWE but thin evidence edges), adaptive sweep
/// guidance scales from 1 -> 2 -> 3 sweeps.
#[must_use]
pub fn evaluate_finding_hot_meta(
    finding_id: &str,
    cwe_id: &str,
    severity: &str,
    step_count: usize,
    smt_checked: bool,
    has_owasp_meta: bool,
    sweeps_executed: u8,
) -> FindingHotMeta {
    let matched = usize::from(!cwe_id.is_empty())
        + usize::from(has_owasp_meta)
        + usize::from(step_count > 0)
        + usize::from(smt_checked);
    let fok = clamp01(matched as f64 / 4.0);
    let observed_edges = usize::from(step_count >= 1)
        + usize::from(step_count >= 2)
        + usize::from(smt_checked)
        + usize::from(has_owasp_meta);
    let edge_completeness = clamp01(observed_edges as f64 / 4.0);
    let tot_active = fok >= 0.35 && edge_completeness < 0.55;
    let recommended_sweeps = if tot_active && !smt_checked {
        3
    } else if tot_active || step_count >= 3 {
        2
    } else {
        1
    };

    let s1_conf = match severity {
        "error" | "critical" | "high" => 0.85,
        "warning" | "medium" => 0.68,
        _ => 0.45,
    };
    let step_factor = (step_count.max(1) as f64 / 3.0).min(1.0);
    let verify_rate = if smt_checked { 0.90 } else { 0.62 };
    let sweep_bonus = if sweeps_executed >= 2 { 0.08 } else { 0.0 };
    let convergence = round4(clamp01(
        0.38 * verify_rate + 0.28 * s1_conf + 0.22 * step_factor + 0.12 + sweep_bonus,
    ));
    let awareness_ignited = convergence >= IGNITION_THRESHOLD;
    let drift = (s1_conf - convergence).abs();
    let misrepresentation_blocked = (!awareness_ignited && s1_conf >= 0.80) || drift > MISREP_DRIFT_LIMIT;
    let calibrated_confidence = round4(if misrepresentation_blocked {
        convergence.min(0.35)
    } else {
        s1_conf.min(convergence + 0.08)
    });

    let digest_input = format!(
        "hot|{finding_id}|{cwe_id}|{fok:.4}|{edge_completeness:.4}|{convergence:.4}|{misrepresentation_blocked}"
    );
    let receipt_digest = sha256_hex(digest_input.as_bytes())[..16].to_string();

    FindingHotMeta {
        fok_score: round4(fok),
        edge_completeness: round4(edge_completeness),
        tot_active,
        recommended_sweeps,
        sweeps_executed: sweeps_executed.max(1),
        tot_resweep_corroborated: false,
        competing_sanitizer_detected: false,
        recurrent_convergence: convergence,
        awareness_ignited,
        misrepresentation_blocked,
        calibrated_confidence,
        receipt_digest,
        bipolar_support_damped: 0.0,
        bipolar_refute_damped: 0.0,
        net_bipolar_margin: 0.0,
        distinct_support_lineages: 0,
        distinct_refute_lineages: 0,
        lexical_certain_blocked: !smt_checked,
        causal_pn: 0.0,
        causal_ps: 0.0,
        causal_verdict: String::from("correlated_unverified"),
        ontology_grounded: false,
        compound_chain_member: false,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

/// Computes lineage-damped bipolar strength: `k` independent lineages contribute full weight while
/// repeated signals within the same lineage are damped by `1 / sqrt(same_lineage_hits)`.
#[inline]
#[must_use]
pub fn damped_lineage_strength(distinct_lineages: u8, same_lineage_hits: usize) -> f64 {
    if distinct_lineages == 0 {
        return 0.0;
    }
    let base = (f64::from(distinct_lineages) / 5.0).min(1.0);
    let dup = same_lineage_hits.max(1) as f64;
    let damp = if dup > 1.0 { 1.0 / dup.sqrt() } else { 1.0 };
    round4(clamp01(base * (0.75 + 0.25 * damp)))
}

/// Binds Code-SCM counterfactual verification (`CausalScmReceipt`) into the HOT metacognitive
/// layer using Bipolar Epistemic support/refutation, `1/sqrt(k)` lineage damping,
/// `lexical_certain_blocked`, and Subtractive-Only misrepresentation blocking (`Project Logos Core 6.0`).
#[must_use]
pub fn apply_causal_bipolar_hot_binding(
    mut meta: FindingHotMeta,
    scm: &crate::causal_scm::CausalScmReceipt,
    same_lineage_hits: usize,
) -> FindingHotMeta {
    let support = damped_lineage_strength(scm.independent_support_lineages, same_lineage_hits);
    let refute = damped_lineage_strength(scm.independent_refute_lineages, 1);
    let margin = round4(support - refute);
    let lexical_only = scm.verdict == crate::causal_scm::CausalVerdict::CorrelatedUnverified;

    meta.bipolar_support_damped = support;
    meta.bipolar_refute_damped = refute;
    meta.net_bipolar_margin = margin;
    meta.distinct_support_lineages = scm.independent_support_lineages;
    meta.distinct_refute_lineages = scm.independent_refute_lineages;
    meta.lexical_certain_blocked = lexical_only;
    meta.causal_pn = scm.probability_of_necessity;
    meta.causal_ps = scm.probability_of_sufficiency;
    meta.causal_verdict = scm.verdict.as_str().to_owned();
    meta.ontology_grounded = !scm.cwe_pillar.is_empty();

    // Subtractive-Only Causal Enforcement:
    // 1) SpuriousConfounded (PN == 0) MUST trigger misrepresentation_blocked & confidence collapse.
    // 2) Lexical-only matches are capped below 0.78 (never falsely promoted to formal certainty).
    if scm.verdict == crate::causal_scm::CausalVerdict::SpuriousConfounded || scm.confounder_detected {
        meta.misrepresentation_blocked = true;
        meta.awareness_ignited = false;
        meta.recurrent_convergence = round4(meta.recurrent_convergence.min(0.20));
        meta.calibrated_confidence = round4(meta.calibrated_confidence.min(0.15));
        meta.sweeps_executed = meta.sweeps_executed.max(3);
    } else if lexical_only {
        meta.calibrated_confidence = round4(meta.calibrated_confidence.min(0.78));
    } else if scm.verdict == crate::causal_scm::CausalVerdict::VerifiedCausal && margin > 0.0 {
        // Verified causal multi-lineage convergence (still bounded <= 0.96, never arbitrary self-boost).
        meta.edge_completeness = round4(meta.edge_completeness.max(0.85));
        meta.awareness_ignited = true;
        meta.calibrated_confidence = round4(
            meta.calibrated_confidence
                .min(0.96)
                .max((0.60 + 0.32 * margin).min(0.92)),
        );
        meta.sweeps_executed = meta.sweeps_executed.max(2);
    }

    let seal_in = format!(
        "hot_causal|{}|{}|{support:.4}|{refute:.4}|{:.4}|{}",
        meta.receipt_digest,
        meta.causal_verdict,
        meta.calibrated_confidence,
        scm.causal_seal
    );
    meta.receipt_digest = sha256_hex(seal_in.as_bytes())[..16].to_owned();
    meta.execution_authority = false;
    meta.self_reward = 0.0;
    meta.phenomenal_consciousness_proven = false;
    meta
}

/// Applies real EDB 2nd-sweep verification outcome to a HOT receipt:
/// - If the 2nd sweep corroborated additional function/guard edges without competing sanitizers,
///   marks `tot_resweep_corroborated = true` and lifts `edge_completeness`.
/// - If a competing sanitizer was discovered in the same enclosing function, lowers `recurrent_convergence`
///   and `calibrated_confidence` (Subtractive-Only!).
#[must_use]
pub fn apply_tot_resweep_outcome(
    mut meta: FindingHotMeta,
    extra_corroborating_edges: usize,
    competing_sanitizer: bool,
    sweeps_executed: u8,
) -> FindingHotMeta {
    meta.sweeps_executed = sweeps_executed.max(2);
    meta.competing_sanitizer_detected = competing_sanitizer;
    if competing_sanitizer {
        meta.recurrent_convergence = round4((meta.recurrent_convergence - 0.25).max(0.10));
        meta.awareness_ignited = meta.recurrent_convergence >= IGNITION_THRESHOLD;
        meta.calibrated_confidence = round4(meta.calibrated_confidence.min(meta.recurrent_convergence));
        meta.tot_resweep_corroborated = false;
    } else if extra_corroborating_edges > 0 {
        meta.edge_completeness = round4((meta.edge_completeness + 0.20 * (extra_corroborating_edges.min(2) as f64)).min(1.0));
        meta.tot_resweep_corroborated = true;
    }
    meta.execution_authority = false;
    meta.self_reward = 0.0;
    meta.phenomenal_consciousness_proven = false;
    meta
}

/// Aggregates finding-level HOT receipts into a report-level metacognitive summary.
#[must_use]
pub fn summarize_report_hot(metas: &[&FindingHotMeta]) -> ReportHotSummary {
    let n = metas.len();
    let ignited_count = metas.iter().filter(|m| m.awareness_ignited).count();
    let tot_triggered_count = metas.iter().filter(|m| m.tot_active).count();
    let multi_sweep_findings = metas.iter().filter(|m| m.sweeps_executed >= 2).count();
    let misrepresentation_blocked_count = metas.iter().filter(|m| m.misrepresentation_blocked).count();
    let avg_calibrated_confidence = if n == 0 {
        0.0
    } else {
        round4(metas.iter().map(|m| m.calibrated_confidence).sum::<f64>() / (n as f64))
    };
    let causal_verified_count = metas
        .iter()
        .filter(|m| m.causal_verdict == "verified_causal")
        .count();
    let spurious_confounded_count = metas
        .iter()
        .filter(|m| m.causal_verdict == "spurious_confounded")
        .count();
    let avg_causal_pn = if n == 0 {
        0.0
    } else {
        round4(metas.iter().map(|m| m.causal_pn).sum::<f64>() / (n as f64))
    };
    let avg_bipolar_margin = if n == 0 {
        0.0
    } else {
        round4(metas.iter().map(|m| m.net_bipolar_margin).sum::<f64>() / (n as f64))
    };
    ReportHotSummary {
        findings_evaluated: n,
        ignited_count,
        tot_triggered_count,
        multi_sweep_findings,
        misrepresentation_blocked_count,
        avg_calibrated_confidence,
        causal_verified_count,
        spurious_confounded_count,
        avg_causal_pn,
        avg_bipolar_margin,
        chokepoint_count: 0,
        chokepoint_compression_ratio: 1.0,
        ontology_cwe_coverage_pct: crate::security_ontology::security_ontology().stats.unless_coverage_pct,
        compound_attack_chains_count: 0,
        lateral_prevention_gaps_count: 0,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}


pub fn hot_constitutional_invariants_hold(meta: &FindingHotMeta) -> bool {
    const MAX_HOT_SWEEPS: u8 = 5;
    !meta.execution_authority
        && meta.self_reward == 0.0
        && !meta.phenomenal_consciousness_proven
        && meta.sweeps_executed <= MAX_HOT_SWEEPS
        && meta.calibrated_confidence.is_finite()
        && (0.0..=1.0).contains(&meta.calibrated_confidence)
        && meta.fok_score.is_finite()
        && (0.0..=1.0).contains(&meta.fok_score)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_meta_triggers_tot_on_thin_edges_and_preserves_constitutional_invariants() {
        let thin = evaluate_finding_hot_meta("f-thin", "CWE-89", "error", 0, false, false, 1);
        assert!(thin.tot_active || thin.edge_completeness < 0.55);
        assert!(!thin.execution_authority);
        assert_eq!(thin.self_reward, 0.0);
        assert!(!thin.phenomenal_consciousness_proven);

        let grounded = evaluate_finding_hot_meta("f-ok", "CWE-89", "error", 4, true, true, 2);
        assert!(grounded.awareness_ignited);
        assert!(!grounded.misrepresentation_blocked);
        assert!(grounded.calibrated_confidence <= 0.85);
        assert_eq!(grounded.receipt_digest.len(), 16);

        // Project Logos Core 6.0: Bipolar Epistemic lineage damping & Subtractive-Only Confounder block
        let causal_ok = crate::causal_scm::CausalScmReceipt {
            verdict: crate::causal_scm::CausalVerdict::VerifiedCausal,
            probability_of_necessity: 1.0,
            probability_of_sufficiency: 0.96,
            actual_cause_nodes: vec![1, 2],
            chokepoint_node_id: Some(1),
            unless_prevention_gap: String::from("unless parameterized_query_binding_dominates_sink"),
            independent_support_lineages: 4,
            independent_refute_lineages: 0,
            confounder_detected: false,
            cwe_pillar: String::from("CWE-707:ImproperNeutralization"),
            target_asset_class: String::from("Database"),
            impact_outcome: String::from("DataExfiltration"),
            unless_verdict: String::from("allow"),
            ontology_isa_depth: 2,
            spoofed_sanitizer_detected: false,
            causal_seal: String::from("abcdef0123456789"),
        };
        let bound_single = apply_causal_bipolar_hot_binding(grounded.clone(), &causal_ok, 1);
        let bound_echo = apply_causal_bipolar_hot_binding(grounded.clone(), &causal_ok, 4);
        assert!(bound_single.bipolar_support_damped > bound_echo.bipolar_support_damped);
        assert!(!bound_single.lexical_certain_blocked);
        assert!(!bound_single.misrepresentation_blocked);
        assert_eq!(bound_single.causal_pn, 1.0);

        let confounded = crate::causal_scm::CausalScmReceipt {
            verdict: crate::causal_scm::CausalVerdict::SpuriousConfounded,
            probability_of_necessity: 0.0,
            probability_of_sufficiency: 0.0,
            confounder_detected: true,
            independent_support_lineages: 1,
            independent_refute_lineages: 2,
            ..causal_ok
        };
        let blocked = apply_causal_bipolar_hot_binding(grounded, &confounded, 1);
        assert!(blocked.misrepresentation_blocked);
        assert!(!blocked.awareness_ignited);
        assert!(blocked.calibrated_confidence <= 0.15);
        assert!(!blocked.execution_authority);
        assert_eq!(blocked.self_reward, 0.0);
    }
}
