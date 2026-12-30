// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 7: Model-Agnostic One-Click A/B Panel Calibration & Regression Gate.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// Result of a panel on one labelled evaluation set. `None` means that nobody measured the value; it
/// never stands for zero or for an assumed baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPanelMetrics {
    pub panel_id: String,
    pub sota_primary_model: String,
    pub sota_counterpoint_model: String,
    pub distilled_model: String,
    pub brier_ema: Option<f64>,
    pub recall_pct: Option<f64>,
    pub false_positive_count: usize,
    pub blind_holdout_leak_detected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPanelAbDecision {
    pub verdict: String,
    /// The panel in use after the decision, or `None` when no champion was ever measured.
    pub active_panel_id: Option<String>,
    pub brier_delta: Option<f64>,
    pub recall_delta_pct: Option<f64>,
    pub rolled_back_to_champion: bool,
    pub reasons: Vec<String>,
    pub execution_authority: bool,
    pub self_reward: f64,
}

/// Verdict when the values to compare do not exist. It never promotes a panel.
pub const VERDICT_NOT_MEASURED: &str = "not_measured";

impl ModelPanelAbDecision {
    fn not_measured(active_panel_id: Option<String>, reason: &str) -> Self {
        Self {
            verdict: String::from(VERDICT_NOT_MEASURED),
            active_panel_id,
            brier_delta: None,
            recall_delta_pct: None,
            rolled_back_to_champion: false,
            reasons: vec![reason.to_string()],
            execution_authority: false,
            self_reward: 0.0,
        }
    }

    #[must_use]
    pub fn is_measured(&self) -> bool {
        self.verdict != VERDICT_NOT_MEASURED
    }
}

/// Compares two panels that were both measured. Without measured values on both sides the verdict is
/// [`VERDICT_NOT_MEASURED`] and the champion, if there is one, stays.
#[must_use]
pub fn evaluate_model_panel_ab_gate(
    champion: Option<&ModelPanelMetrics>,
    challenger: Option<&ModelPanelMetrics>,
) -> ModelPanelAbDecision {
    let (Some(champion), Some(challenger)) = (champion, challenger) else {
        return ModelPanelAbDecision::not_measured(
            champion.map(|c| c.panel_id.clone()),
            "no_measured_champion_and_challenger",
        );
    };
    let finite = |v: Option<f64>| v.filter(|x| x.is_finite());
    let (Some(champion_brier), Some(challenger_brier)) =
        (finite(champion.brier_ema), finite(challenger.brier_ema))
    else {
        return ModelPanelAbDecision::not_measured(
            Some(champion.panel_id.clone()),
            "brier_not_measured",
        );
    };
    let (Some(champion_recall), Some(challenger_recall)) =
        (finite(champion.recall_pct), finite(challenger.recall_pct))
    else {
        return ModelPanelAbDecision::not_measured(
            Some(champion.panel_id.clone()),
            "recall_not_measured",
        );
    };
    let mut reasons = Vec::new();
    let brier_delta = ((challenger_brier - champion_brier) * 10_000.0).round() / 10_000.0;
    let recall_delta = ((challenger_recall - champion_recall) * 100.0).round() / 100.0;

    if challenger.blind_holdout_leak_detected {
        reasons.push(String::from("blind_holdout_leakage_detected"));
    }
    if challenger.sota_primary_model.eq_ignore_ascii_case(&challenger.sota_counterpoint_model) {
        reasons.push(String::from("non_independent_sota_panel_models"));
    }
    if brier_delta >= 0.03 {
        reasons.push(format!("brier_regression_exceeded_0.03:{brier_delta:+.4}"));
    }
    if recall_delta < 0.0 {
        reasons.push(format!("recall_regression:{recall_delta:+.2}%"));
    }
    if challenger.false_positive_count > champion.false_positive_count {
        reasons.push(format!(
            "false_positive_regression:{}->{}",
            champion.false_positive_count, challenger.false_positive_count
        ));
    }

    let rollback = !reasons.is_empty();
    if !rollback {
        reasons.push(String::from("challenger_passed_all_calibration_and_recall_gates"));
    }

    ModelPanelAbDecision {
        verdict: String::from(if rollback { "rollback_to_champion" } else { "promote_challenger_shadow" }),
        active_panel_id: Some(if rollback { champion.panel_id.clone() } else { challenger.panel_id.clone() }),
        brier_delta: Some(brier_delta),
        recall_delta_pct: Some(recall_delta),
        rolled_back_to_champion: rollback,
        reasons,
        execution_authority: false,
        self_reward: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_panel_ab_calibration_promotes_improved_panel_and_rolls_back_regressions() {
        let champ = ModelPanelMetrics {
            panel_id: String::from("panel-v1"),
            sota_primary_model: String::from("model-a-v1"),
            sota_counterpoint_model: String::from("model-b-v1"),
            distilled_model: String::from("mini-v1"),
            brier_ema: Some(0.11),
            recall_pct: Some(88.5),
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };
        let better = ModelPanelMetrics {
            panel_id: String::from("panel-v2"),
            sota_primary_model: String::from("model-a-v2"),
            sota_counterpoint_model: String::from("model-b-v2"),
            distilled_model: String::from("mini-v2"),
            brier_ema: Some(0.09),
            recall_pct: Some(91.2),
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };
        let dec_ok = evaluate_model_panel_ab_gate(Some(&champ), Some(&better));
        assert_eq!(dec_ok.verdict, "promote_challenger_shadow");
        assert!(!dec_ok.rolled_back_to_champion && !dec_ok.execution_authority && dec_ok.self_reward == 0.0);

        let regressed = ModelPanelMetrics { brier_ema: Some(0.15), ..better.clone() };
        let dec_rb = evaluate_model_panel_ab_gate(Some(&champ), Some(&regressed));
        assert_eq!(dec_rb.verdict, "rollback_to_champion");
        assert_eq!(dec_rb.active_panel_id.as_deref(), Some("panel-v1"));

        let leaked = ModelPanelMetrics { blind_holdout_leak_detected: true, ..better.clone() };
        assert!(evaluate_model_panel_ab_gate(Some(&champ), Some(&leaked)).rolled_back_to_champion);

        // A value that nobody measured never promotes and never becomes a number.
        for unknown in [
            ModelPanelMetrics { recall_pct: None, ..better.clone() },
            ModelPanelMetrics { brier_ema: None, ..better.clone() },
            ModelPanelMetrics { recall_pct: Some(f64::NAN), ..better.clone() },
        ] {
            for dec in [
                evaluate_model_panel_ab_gate(Some(&champ), Some(&unknown)),
                evaluate_model_panel_ab_gate(Some(&unknown), Some(&better)),
            ] {
                assert_eq!(dec.verdict, VERDICT_NOT_MEASURED);
                assert_eq!((dec.brier_delta, dec.recall_delta_pct), (None, None));
                assert!(!dec.is_measured());
            }
        }
        let none = evaluate_model_panel_ab_gate(None, Some(&better));
        assert_eq!(none.verdict, VERDICT_NOT_MEASURED);
        assert_eq!(none.active_panel_id, None);
    }
}
