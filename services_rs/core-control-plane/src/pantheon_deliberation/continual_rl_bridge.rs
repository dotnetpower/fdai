// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only Sutton Continual RL Advisory Bridge for Core Control Plane Pantheon Deliberation.
//!
//! Hard invariants:
//! - Strictly advisory & read-only (`execution_authority = false`, `self_reward = 0.0`).
//! - Never mutates policy weights from LLM prose or self-assessments; loads persisted external
//!   oracle state from `.fdai/state/continual_sutton_rl_state.json` when available, falling back
//!   cleanly to a neutral `ContinualRlPolicyEngine::new()` without panicking.
//! - Uses real `fdai_domain_core::continual_options::encode_agnostic_state_features` and
//!   `ContinualRlPolicyEngine::select_option` driven by HOT drift, causal PN, and research depth.

use fdai_domain_core::continual_options::{encode_agnostic_state_features, sanitize_unit_float};
use fdai_domain_core::continual_rl_core::ContinualRlPolicyEngine;
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::path::PathBuf;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::SystemTime;

static PANTHEON_RL_READONLY_SNAPSHOT: OnceLock<StdMutex<(Option<SystemTime>, ContinualRlPolicyEngine)>> =
    OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliberationSuttonRlAdvisory {
    pub option_code: String,
    pub option_idx: usize,
    pub state_bucket: usize,
    pub q_value: f64,
    pub dyna_expected_utility: f64,
    pub policy_mode: String,
    pub recommended_second_tool: String,
    pub directive_text: String,
    pub total_external_updates_loaded: u64,
    pub self_reward: f64,
    pub execution_authority: bool,
}

impl DeliberationSuttonRlAdvisory {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "option_code": self.option_code,
            "option_idx": self.option_idx,
            "state_bucket": self.state_bucket,
            "q_value": (self.q_value * 10_000.0).round() / 10_000.0,
            "dyna_expected_utility": (self.dyna_expected_utility * 10_000.0).round() / 10_000.0,
            "policy_mode": self.policy_mode,
            "recommended_second_tool": self.recommended_second_tool,
            "directive_text": self.directive_text,
            "total_external_updates_loaded": self.total_external_updates_loaded,
            "self_reward": 0.0,
            "execution_authority": false,
        })
    }
}

fn select_from_live_readonly_sutton_rl_engine(
    features: &fdai_domain_core::continual_options::AgnosticStateFeatures,
    exploration_temp: f64,
) -> (fdai_domain_core::continual_rl_core::OptionSelectionDecision, u64) {
    let state_path = std::env::var("FDAI_REPO_ROOT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".fdai/state/continual_sutton_rl_state.json");
    let mtime = std::fs::metadata(&state_path).ok().and_then(|m| m.modified().ok());
    let cell = PANTHEON_RL_READONLY_SNAPSHOT.get_or_init(|| {
        let loaded = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .map(|v| ContinualRlPolicyEngine::from_persisted_json(&v))
            .unwrap_or_default();
        StdMutex::new((mtime, loaded))
    });
    if let Ok(mut guard) = cell.lock() {
        if mtime.is_some() && guard.0 != mtime {
            if let Some(reloaded) = std::fs::read_to_string(&state_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .map(|v| ContinualRlPolicyEngine::from_persisted_json(&v))
            {
                guard.0 = mtime;
                guard.1 = reloaded;
            }
        }
        return (
            guard.1.select_option(features, exploration_temp),
            guard.1.total_external_updates,
        );
    }
    let fallback = ContinualRlPolicyEngine::new();
    (fallback.select_option(features, exploration_temp), 0)
}

/// Maps a Sutton Continual RL `CognitiveOption` code to an allowlisted read-only Pantheon 2nd sweep tool.
#[must_use]
pub fn map_rl_option_to_pantheon_research_tool(
    option_code: &str,
    is_critique_turn: bool,
) -> &'static str {
    match option_code.trim() {
        "O1_CROSS_LAYER_SWEEP" => "query_governance_doc_rag",
        "O2_COUNTERFACTUAL_ELIMINATION" | "O6_STUCK_LOOP_PIVOT" => {
            "query_counterfactual_blast_radius"
        }
        "O3_DYNAMIC_PROBE_SEEDING" | "O4_TARGETED_SYNTHESIS" | "O5_EFFECT_VERIFICATION" => {
            "query_causal_impact_do"
        }
        "O7_MODEL_TIER_ESCALATION" => {
            if is_critique_turn {
                "query_counterfactual_blast_radius"
            } else {
                "query_causal_impact_do"
            }
        }
        _ => {
            if is_critique_turn {
                "query_counterfactual_blast_radius"
            } else {
                "query_governance_doc_rag"
            }
        }
    }
}

/// Selects a read-only Sutton Continual RL cognitive option advisory for Pantheon deliberation
/// using real HOT drift, causal PN, and research coverage signals (`self_reward = 0.0`).
#[must_use]
pub fn select_deliberation_sutton_rl_advisory(
    research_rows: usize,
    hot_drift: f64,
    causal_pn: f64,
    is_critique_turn: bool,
    has_causal_or_rag: bool,
) -> DeliberationSuttonRlAdvisory {
    let safe_drift = sanitize_unit_float(hot_drift, 0.0, 1.0);
    let safe_pn = sanitize_unit_float(causal_pn, 0.0, 1.0);
    let err_density = if research_rows == 0 {
        0.55
    } else if is_critique_turn {
        0.35
    } else {
        0.15
    };
    let delta_obs = if research_rows > 0 && has_causal_or_rag {
        0.30
    } else if research_rows > 0 {
        0.15
    } else {
        -0.15
    };
    let no_change_streak = u32::from(research_rows == 0 && !has_causal_or_rag);
    let features = encode_agnostic_state_features(
        err_density,
        delta_obs,
        no_change_streak,
        safe_drift,
        safe_pn,
        0.50,
    );
    let exploration_temp = (0.35 + safe_drift * 0.65).clamp(0.15, 1.0);
    let (decision, total_external_updates_loaded) =
        select_from_live_readonly_sutton_rl_engine(&features, exploration_temp);
    let code = decision.option.code();
    let rec_tool = map_rl_option_to_pantheon_research_tool(code, is_critique_turn);

    DeliberationSuttonRlAdvisory {
        option_code: String::from(code),
        option_idx: decision.option.index(),
        state_bucket: decision.state_bucket,
        q_value: decision.q_value,
        dyna_expected_utility: decision.dyna_expected_utility,
        policy_mode: String::from(decision.policy_mode.as_str()),
        recommended_second_tool: String::from(rec_tool),
        directive_text: String::from(decision.option.directive_text()),
        total_external_updates_loaded,
        self_reward: 0.0,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pantheon_sutton_rl_advisory_is_readonly_zero_self_reward_and_nan_safe() {
        let adv = select_deliberation_sutton_rl_advisory(0, 0.28, 0.65, true, false);
        assert!(!adv.execution_authority);
        assert_eq!(adv.self_reward, 0.0);
        assert!(!adv.option_code.is_empty());
        assert!(matches!(
            adv.recommended_second_tool.as_str(),
            "query_governance_doc_rag"
                | "query_counterfactual_blast_radius"
                | "query_causal_impact_do"
        ));

        let nan_adv =
            select_deliberation_sutton_rl_advisory(3, f64::NAN, f64::INFINITY, false, true);
        assert!(!nan_adv.execution_authority);
        assert_eq!(nan_adv.self_reward, 0.0);
        assert!(nan_adv.q_value.is_finite());
        assert!(nan_adv.dyna_expected_utility.is_finite());
    }

    #[test]
    fn maps_every_cognitive_option_to_allowlisted_pantheon_research_tool() {
        assert_eq!(
            map_rl_option_to_pantheon_research_tool("O1_CROSS_LAYER_SWEEP", false),
            "query_governance_doc_rag"
        );
        assert_eq!(
            map_rl_option_to_pantheon_research_tool("O2_COUNTERFACTUAL_ELIMINATION", false),
            "query_counterfactual_blast_radius"
        );
        assert_eq!(
            map_rl_option_to_pantheon_research_tool("O3_DYNAMIC_PROBE_SEEDING", false),
            "query_causal_impact_do"
        );
        assert_eq!(
            map_rl_option_to_pantheon_research_tool("O6_STUCK_LOOP_PIVOT", true),
            "query_counterfactual_blast_radius"
        );
    }
}
