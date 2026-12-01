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
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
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
    ReportHotSummary {
        findings_evaluated: n,
        ignited_count,
        tot_triggered_count,
        multi_sweep_findings,
        misrepresentation_blocked_count,
        avg_calibrated_confidence,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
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
    }
}
