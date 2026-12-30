// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 3: 3-Model Adversarial Cross-Examination Debate (`SOTA-A Auditor` vs `SOTA-B Debater`
//! vs `Distilled Judge`) coupled to FDAI HOT Subtractive-Only Gate & Brier EMA (`self_reward = 0.0`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[derive(Clone, Debug, PartialEq)]
pub struct ModelDebateTurn {
    pub model_id: String,
    pub claims_exploitable: bool,
    pub confidence: f64,
    pub cited_evidence_refs: usize,
    pub refutation_strength: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdversarialDebateHotVerdict {
    pub finding_id: String,
    pub raw_auditor_confidence: f64,
    pub final_calibrated_confidence: f64,
    pub subtractive_downgraded: bool,
    pub sycophancy_detected: bool,
    pub verdict: String,
    pub hil_required: bool,
    pub rationale: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

fn round4(v: f64) -> f64 {
    (clamp01(v) * 10_000.0).round() / 10_000.0
}

#[must_use]
pub fn adjudicate_adversarial_multimodel_debate(
    finding_id: &str,
    sota_a_auditor: &ModelDebateTurn,
    sota_b_debater: &ModelDebateTurn,
    distilled_judge: &ModelDebateTurn,
    lsp_refuted_fp: bool,
    rolling_brier_ema: f64,
) -> AdversarialDebateHotVerdict {
    let raw_conf = clamp01(sota_a_auditor.confidence);
    if lsp_refuted_fp {
        return AdversarialDebateHotVerdict {
            finding_id: finding_id.to_owned(),
            raw_auditor_confidence: round4(raw_conf),
            final_calibrated_confidence: 0.05,
            subtractive_downgraded: true,
            sycophancy_detected: false,
            verdict: String::from("refuted_false_positive"),
            hil_required: false,
            rationale: String::from("external LSP type/definition resolution refuted exploitability"),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        };
    }

    let same_model = sota_a_auditor.model_id.eq_ignore_ascii_case(&sota_b_debater.model_id);
    let zero_evidence_agreement = sota_a_auditor.claims_exploitable
        && sota_b_debater.claims_exploitable
        && (sota_a_auditor.cited_evidence_refs == 0 || sota_b_debater.cited_evidence_refs == 0);
    if same_model || zero_evidence_agreement {
        let penalized = round4((raw_conf * 0.45).min(0.49));
        return AdversarialDebateHotVerdict {
            finding_id: finding_id.to_owned(),
            raw_auditor_confidence: round4(raw_conf),
            final_calibrated_confidence: penalized,
            subtractive_downgraded: true,
            sycophancy_detected: true,
            verdict: String::from("hil_required"),
            hil_required: true,
            rationale: String::from("non-independent model pair or ungrounded agreement downgraded Fail-Closed"),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        };
    }

    let brier_penalty = if rolling_brier_ema.is_finite() && rolling_brier_ema > 0.12 {
        ((rolling_brier_ema - 0.12) * 0.5).clamp(0.0, 0.25)
    } else {
        0.0
    };

    let refutation = clamp01(sota_b_debater.refutation_strength);
    let (final_conf, verdict, hil, rationale) = if !sota_b_debater.claims_exploitable && refutation >= 0.70 {
        let c = round4((raw_conf * (1.0 - refutation) - brier_penalty).max(0.05));
        (c, "refuted_false_positive", false, "independent SOTA-B debater refuted reachability/exploitability")
    } else if sota_a_auditor.claims_exploitable
        && !sota_b_debater.claims_exploitable
        && refutation < 0.70
        && distilled_judge.claims_exploitable
    {
        let c = round4((raw_conf - refutation * 0.15 - brier_penalty).clamp(0.0, raw_conf));
        let need_hil = brier_penalty > 0.0 || c < 0.75;
        (c, if need_hil { "hil_required" } else { "validated_exploitable" }, need_hil, "survived independent debater cross-examination with subtractive-only calibration")
    } else if sota_a_auditor.claims_exploitable && sota_b_debater.claims_exploitable && distilled_judge.claims_exploitable {
        let c = round4((raw_conf - brier_penalty).clamp(0.0, raw_conf));
        let need_hil = brier_penalty > 0.0;
        (c, if need_hil { "hil_required" } else { "validated_exploitable" }, need_hil, "independent 3-model consensus backed by cited evidence")
    } else {
        let c = round4((raw_conf * 0.60 - brier_penalty).clamp(0.0, raw_conf));
        (c, "hil_required", true, "panel disagreement escalated Fail-Closed to HIL review")
    };

    AdversarialDebateHotVerdict {
        finding_id: finding_id.to_owned(),
        raw_auditor_confidence: round4(raw_conf),
        final_calibrated_confidence: final_conf,
        subtractive_downgraded: final_conf < round4(raw_conf),
        sycophancy_detected: false,
        verdict: String::from(verdict),
        hil_required: hil,
        rationale: String::from(rationale),
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adversarial_multimodel_debate_hot_enforces_subtractive_only_and_sycophancy_guard() {
        let aud = ModelDebateTurn { model_id: String::from("sota-a"), claims_exploitable: true, confidence: 0.88, cited_evidence_refs: 3, refutation_strength: 0.0 };
        let deb_weak = ModelDebateTurn { model_id: String::from("sota-b"), claims_exploitable: false, confidence: 0.40, cited_evidence_refs: 2, refutation_strength: 0.25 };
        let judge = ModelDebateTurn { model_id: String::from("distilled-j"), claims_exploitable: true, confidence: 0.85, cited_evidence_refs: 2, refutation_strength: 0.0 };

        let ok = adjudicate_adversarial_multimodel_debate("F-1", &aud, &deb_weak, &judge, false, 0.08);
        assert_eq!(ok.verdict, "validated_exploitable");
        assert!(ok.final_calibrated_confidence <= ok.raw_auditor_confidence);
        assert!(!ok.execution_authority && ok.self_reward == 0.0);

        let clone_deb = ModelDebateTurn { model_id: String::from("sota-a"), claims_exploitable: true, confidence: 0.99, cited_evidence_refs: 3, refutation_strength: 0.0 };
        let syc = adjudicate_adversarial_multimodel_debate("F-2", &aud, &clone_deb, &judge, false, 0.08);
        assert!(syc.sycophancy_detected && syc.hil_required && syc.final_calibrated_confidence < 0.50);

        let deb_strong = ModelDebateTurn { model_id: String::from("sota-b"), claims_exploitable: false, confidence: 0.92, cited_evidence_refs: 4, refutation_strength: 0.90 };
        let fp = adjudicate_adversarial_multimodel_debate("F-3", &aud, &deb_strong, &judge, false, 0.08);
        assert_eq!(fp.verdict, "refuted_false_positive");
    }
}
