//! Stage 7: Model-Agnostic One-Click A/B Panel Calibration & Regression Gate.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPanelMetrics {
    pub panel_id: String,
    pub sota_primary_model: String,
    pub sota_counterpoint_model: String,
    pub distilled_model: String,
    pub brier_ema: f64,
    pub recall_pct: f64,
    pub false_positive_count: usize,
    pub blind_holdout_leak_detected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPanelAbDecision {
    pub verdict: String,
    pub active_panel_id: String,
    pub brier_delta: f64,
    pub recall_delta_pct: f64,
    pub rolled_back_to_champion: bool,
    pub reasons: Vec<String>,
    pub execution_authority: bool,
    pub self_reward: f64,
}

#[must_use]
pub fn evaluate_model_panel_ab_gate(
    champion: &ModelPanelMetrics,
    challenger: &ModelPanelMetrics,
) -> ModelPanelAbDecision {
    let mut reasons = Vec::new();
    let brier_delta = if champion.brier_ema.is_finite() && challenger.brier_ema.is_finite() {
        ((challenger.brier_ema - champion.brier_ema) * 10_000.0).round() / 10_000.0
    } else {
        reasons.push(String::from("non_finite_brier_metric"));
        1.0
    };
    let recall_delta = if champion.recall_pct.is_finite() && challenger.recall_pct.is_finite() {
        ((challenger.recall_pct - champion.recall_pct) * 100.0).round() / 100.0
    } else {
        reasons.push(String::from("non_finite_recall_metric"));
        -100.0
    };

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
        active_panel_id: if rollback { champion.panel_id.clone() } else { challenger.panel_id.clone() },
        brier_delta,
        recall_delta_pct: recall_delta,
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
            brier_ema: 0.11,
            recall_pct: 88.5,
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };
        let better = ModelPanelMetrics {
            panel_id: String::from("panel-v2"),
            sota_primary_model: String::from("model-a-v2"),
            sota_counterpoint_model: String::from("model-b-v2"),
            distilled_model: String::from("mini-v2"),
            brier_ema: 0.09,
            recall_pct: 91.2,
            false_positive_count: 0,
            blind_holdout_leak_detected: false,
        };
        let dec_ok = evaluate_model_panel_ab_gate(&champ, &better);
        assert_eq!(dec_ok.verdict, "promote_challenger_shadow");
        assert!(!dec_ok.rolled_back_to_champion && !dec_ok.execution_authority && dec_ok.self_reward == 0.0);

        let regressed = ModelPanelMetrics { brier_ema: 0.15, ..better.clone() };
        let dec_rb = evaluate_model_panel_ab_gate(&champ, &regressed);
        assert_eq!(dec_rb.verdict, "rollback_to_champion");
        assert_eq!(dec_rb.active_panel_id, "panel-v1");

        let leaked = ModelPanelMetrics { blind_holdout_leak_detected: true, ..better };
        assert!(evaluate_model_panel_ab_gate(&champ, &leaked).rolled_back_to_champion);
    }
}
