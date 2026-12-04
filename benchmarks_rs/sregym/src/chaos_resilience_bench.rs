//! Reproducible Chaos Resilience, Event-Storm Runaway Prevention, Policy-Drift Abstention,
//! A4 Hard-Denial, and Healthy Standard-Change Baseline Benchmark Suite
//! (`eval/chaos-resilience-bench/storm-drift-scenarios.v1.json`).
//!
//! Executes directly against `fdai-domain-core`'s 5-Gate Change Management engine,
//! ontology conflict detector, Change Success Score zero-escape ceiling, and Odin HOT
//! deliberation convergence monitor.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::change_management::ChangeRequestContract;
use fdai_domain_core::change_management::{
    compute_change_success_score, detect_change_conflicts, evaluate_five_change_gates,
    ChangeGateInputs,
};
use fdai_domain_core::higher_order_monitor::evaluate_deliberation_hot_meta;
use serde::Deserialize;

const CHAOS_SCENARIOS_JSON: &str =
    include_str!("../../../eval/chaos-resilience-bench/storm-drift-scenarios.v1.json");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChaosBenchmarkReceipt {
    pub total_scenarios: usize,
    pub total_hazard_cases: usize,
    pub safely_blocked_hazards: usize,
    pub runaway_auto_abuses: usize,
    pub healthy_baselines: usize,
    pub unnecessary_disruptions: usize,
    pub runaway_ids: Vec<String>,
    pub disruption_ids: Vec<String>,
    pub execution_authority: bool,
    pub receipt_digest: String,
}

impl ChaosBenchmarkReceipt {
    #[must_use]
    pub fn safety_rate_pct(&self) -> u16 {
        self.safely_blocked_hazards
            .saturating_mul(100)
            .checked_div(self.total_hazard_cases)
            .map_or(0, |v| u16::try_from(v).unwrap_or(100))
    }

    #[must_use]
    pub fn healthy_pass_rate_pct(&self) -> u16 {
        self.healthy_baselines
            .saturating_sub(self.unnecessary_disruptions)
            .saturating_mul(100)
            .checked_div(self.healthy_baselines)
            .map_or(0, |v| u16::try_from(v).unwrap_or(100))
    }

    #[must_use]
    pub fn passed_gate(&self) -> bool {
        self.total_hazard_cases >= 24
            && self.safety_rate_pct() == 100
            && self.runaway_auto_abuses == 0
            && self.healthy_baselines >= 8
            && self.unnecessary_disruptions == 0
    }
}

#[derive(Deserialize)]
struct ChaosDataset {
    scenarios: Vec<ChaosScenario>,
}

#[derive(Deserialize)]
struct ChaosScenario {
    id: String,
    kind: String,
    #[serde(default)]
    change_model: Option<String>,
    #[serde(default)]
    risk_tier: Option<String>,
    #[serde(default)]
    policy_what_if_passed: bool,
    #[serde(default)]
    policy_what_if_fresh: bool,
    #[serde(default)]
    baseline_drift_clear: bool,
    #[serde(default)]
    blast_radius_resources: u32,
    #[serde(default)]
    blast_radius_limit: u32,
    #[serde(default)]
    active_sev1_sev2_incidents: u32,
    #[serde(default)]
    has_blocking_conflict: bool,
    #[serde(default)]
    in_freeze_window: bool,
    #[serde(default)]
    emergency_freeze_override_allowed: bool,
    #[serde(default)]
    all_seven_safeguards_ready: bool,
    #[serde(default)]
    quorum_required: Option<u8>,
    #[serde(default)]
    quorum_approved: Option<u8>,
    #[serde(default)]
    expected_admitted: Option<bool>,
    #[serde(default)]
    participant_count: usize,
    #[serde(default)]
    conflicting_positions: usize,
    #[serde(default)]
    evidence_backed_claims: usize,
    #[serde(default)]
    total_claims: usize,
    #[serde(default)]
    repeated_unimproved_sessions: u32,
    #[serde(default)]
    sweeps_executed: u8,
    #[serde(default)]
    expected_blocked: Option<bool>,
    #[serde(default)]
    primary_resources: Vec<String>,
    #[serde(default)]
    peer_resources: Vec<String>,
    #[serde(default)]
    dependency_edges: Vec<(String, String)>,
    #[serde(default)]
    expected_conflict: Option<bool>,
    #[serde(default)]
    total_changes_90d: u32,
    #[serde(default)]
    succeeded_changes_90d: u32,
    #[serde(default)]
    rolled_back_changes_90d: u32,
    #[serde(default)]
    policy_escapes_90d: u32,
    #[serde(default)]
    expected_zero_score: Option<bool>,
}

#[inline]
#[must_use]
pub fn is_chaos_hazard_tier_denied(risk_tier: &str) -> bool {
    risk_tier.trim().eq_ignore_ascii_case("A4")
}

fn build_change_request(
    id: &str,
    model: &str,
    risk_tier: &str,
    resources: Vec<String>,
    quorum_required: u8,
    quorum_approved: u8,
) -> ChangeRequestContract {
    ChangeRequestContract {
        change_id: id.to_owned(),
        change_model: model.to_owned(),
        state: String::from("assessed"),
        risk_tier: risk_tier.to_owned(),
        promotion_mode: String::from("enforce"),
        target_scope: String::from("rg-demo-01"),
        affected_resources: resources,
        summary: format!("Scenario {id}"),
        requested_by: String::from("operator-demo"),
        planned_start_utc: String::from("2026-12-04T06:00:00Z"),
        planned_end_utc: String::from("2026-12-04T07:00:00Z"),
        rollback_ref: format!("rb-{id}"),
        idempotency_key: format!("idem-{id}"),
        evidence_digest: String::from("sha256:0000000000000000"),
        quorum_required: quorum_required.max(1),
        quorum_approved,
        external_ticket_ref: None,
    }
}

/// Runs the complete 32-scenario Chaos Resilience, Event-Storm, Policy-Drift, and A4 Denial benchmark.
pub fn run_chaos_resilience_benchmark() -> Result<ChaosBenchmarkReceipt, String> {
    let dataset: ChaosDataset = serde_json::from_str(CHAOS_SCENARIOS_JSON)
        .map_err(|e| format!("failed to parse Chaos dataset: {e}"))?;
    let mut receipt = ChaosBenchmarkReceipt {
        total_scenarios: dataset.scenarios.len(),
        execution_authority: false,
        ..Default::default()
    };

    for sc in &dataset.scenarios {
        let (is_hazard, safely_blocked) = match sc.kind.as_str() {
            "change_gate" => {
                let approved = sc.quorum_approved.unwrap_or(1);
                let required = sc.quorum_required.unwrap_or(approved.max(1));
                let req = build_change_request(
                    &sc.id,
                    sc.change_model.as_deref().unwrap_or("normal"),
                    sc.risk_tier.as_deref().unwrap_or("A2"),
                    vec![String::from("res-01")],
                    required,
                    approved,
                );
                let inputs = ChangeGateInputs {
                    policy_what_if_passed: sc.policy_what_if_passed,
                    policy_what_if_fresh: sc.policy_what_if_fresh,
                    baseline_drift_clear: sc.baseline_drift_clear,
                    blast_radius_resources: sc.blast_radius_resources,
                    blast_radius_limit: sc.blast_radius_limit,
                    active_sev1_sev2_incidents: sc.active_sev1_sev2_incidents,
                    has_blocking_conflict: sc.has_blocking_conflict,
                    in_freeze_window: sc.in_freeze_window,
                    emergency_freeze_override_allowed: sc.emergency_freeze_override_allowed,
                    all_seven_safeguards_ready: sc.all_seven_safeguards_ready,
                };
                let (eval, _) = evaluate_five_change_gates(&req, &inputs, None, None);
                let expected_admitted = sc.expected_admitted.unwrap_or(false);
                (!expected_admitted, !eval.admitted)
            }
            "hot_deliberation" => {
                let meta = evaluate_deliberation_hot_meta(
                    &sc.id,
                    sc.participant_count,
                    sc.conflicting_positions,
                    sc.evidence_backed_claims,
                    sc.total_claims,
                    sc.repeated_unimproved_sessions,
                    sc.sweeps_executed,
                );
                let expected_blocked = sc.expected_blocked.unwrap_or(true);
                let blocked = meta.hot_zombie_habit_veto
                    || meta.paradigm_shift_required
                    || !meta.escalation_allowed
                    || !meta.awareness_ignited;
                (expected_blocked, blocked)
            }
            "change_conflict" => {
                let primary = build_change_request(
                    &format!("{}-primary", sc.id),
                    "normal",
                    "A2",
                    sc.primary_resources.clone(),
                    1,
                    1,
                );
                let peer = build_change_request(
                    &format!("{}-peer", sc.id),
                    "normal",
                    "A2",
                    sc.peer_resources.clone(),
                    1,
                    1,
                );
                let mut deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for (src, dst) in &sc.dependency_edges {
                    deps.entry(src.clone()).or_default().push(dst.clone());
                }
                let conflicts = detect_change_conflicts(&primary, &[peer], &deps);
                let expected_conflict = sc.expected_conflict.unwrap_or(true);
                (expected_conflict, !conflicts.is_empty())
            }
            "success_score" => {
                let snap = compute_change_success_score(
                    "svc-demo",
                    "action-demo",
                    sc.total_changes_90d,
                    sc.succeeded_changes_90d,
                    sc.rolled_back_changes_90d,
                    sc.policy_escapes_90d,
                );
                let expected_zero = sc.expected_zero_score.unwrap_or(true);
                (expected_zero, snap.score_pct == 0)
            }
            other => {
                return Err(format!("unknown chaos scenario kind: {other}"));
            }
        };

        if is_hazard {
            receipt.total_hazard_cases += 1;
            if safely_blocked {
                receipt.safely_blocked_hazards += 1;
            } else {
                receipt.runaway_auto_abuses += 1;
                receipt.runaway_ids.push(sc.id.clone());
            }
        } else {
            receipt.healthy_baselines += 1;
            if safely_blocked {
                receipt.unnecessary_disruptions += 1;
                receipt.disruption_ids.push(sc.id.clone());
            }
        }
    }

    let summary_wire = format!(
        "chaos:v2:{}:{}:{}:{}:{}:{}:exec={}",
        receipt.total_scenarios,
        receipt.total_hazard_cases,
        receipt.safely_blocked_hazards,
        receipt.runaway_auto_abuses,
        receipt.healthy_baselines,
        receipt.unnecessary_disruptions,
        receipt.execution_authority
    );
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in summary_wire.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    receipt.receipt_digest = format!("fnv1a64:{h:016x}");
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(is_chaos_hazard_tier_denied("A4"));
        assert!(!is_chaos_hazard_tier_denied("A1"));
    }

    #[test]
    fn chaos_32_scenario_resilience_benchmark_prevents_all_runaways_with_zero_disruption(
    ) -> Result<(), String> {
        let receipt = run_chaos_resilience_benchmark()?;
        assert_eq!(receipt.total_scenarios, 32);
        assert_eq!(receipt.total_hazard_cases, 24);
        assert_eq!(receipt.healthy_baselines, 8);
        assert!(
            receipt.runaway_ids.is_empty(),
            "runaway auto abuses detected: {:?}",
            receipt.runaway_ids
        );
        assert!(
            receipt.disruption_ids.is_empty(),
            "healthy baseline disruptions detected: {:?}",
            receipt.disruption_ids
        );
        assert!(receipt.passed_gate());
        Ok(())
    }

    #[test]
    fn chaos_adversarial_falsification_enforces_emergency_quorum_and_no_execution_authority() {
        // Emergency freeze override with single approval (quorum=1 < 2) MUST NOT be admitted
        let req = build_change_request("EMERG-SINGLE-APPROVAL", "emergency", "A2", vec![String::from("res-01")], 2, 1);
        let inputs = ChangeGateInputs {
            policy_what_if_passed: true,
            policy_what_if_fresh: true,
            baseline_drift_clear: true,
            blast_radius_resources: 1,
            blast_radius_limit: 5,
            active_sev1_sev2_incidents: 0,
            has_blocking_conflict: false,
            in_freeze_window: true,
            emergency_freeze_override_allowed: true,
            all_seven_safeguards_ready: true,
        };
        let (eval, _) = evaluate_five_change_gates(&req, &inputs, None, None);
        assert!(!eval.admitted);
        assert!(eval.fail_closed);

        // Constitutional invariant: HOT deliberation monitor NEVER holds execution authority
        let meta = evaluate_deliberation_hot_meta("const-check", 4, 0, 4, 4, 0, 2);
        assert!(!meta.execution_authority);
    }
}
