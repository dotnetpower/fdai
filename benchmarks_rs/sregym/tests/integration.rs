// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_contracts::change_management::ChangeRequestContract;
use fdai_domain_core::change_management::{evaluate_five_change_gates, ChangeGateInputs};
use fdai_domain_core::higher_order_monitor::evaluate_deliberation_hot_meta;
use fdai_sregym::chaos_resilience_bench::{
    is_chaos_hazard_tier_denied, run_chaos_resilience_benchmark,
};
use fdai_sregym::sse_guard::SseLeaseDropGuard;
use fdai_sregym::build_service_descriptor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn descriptor_and_sse_drop_cancellation_safety_hold() {
    assert_eq!(build_service_descriptor().validate(), Ok(()));
    let leases = Arc::new(AtomicUsize::new(0));
    {
        let _g = SseLeaseDropGuard::acquire(Arc::clone(&leases));
        assert_eq!(leases.load(Ordering::SeqCst), 1);
    }
    assert_eq!(leases.load(Ordering::SeqCst), 0);
}

#[test]
fn try_acquire_enforces_cap_and_drop_releases_without_underflow() {
    let counter = Arc::new(AtomicUsize::new(0));
    let g1 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    let g2 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    let g3 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    assert!(g1.is_some());
    assert!(g2.is_some());
    assert!(g3.is_none());
    assert_eq!(counter.load(Ordering::SeqCst), 2);
    drop(g1);
    drop(g2);
    assert_eq!(counter.load(Ordering::SeqCst), 0);
}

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
    let req = ChangeRequestContract {
        change_id: String::from("EMERG-SINGLE-APPROVAL"),
        change_model: String::from("emergency"),
        state: String::from("assessed"),
        risk_tier: String::from("A2"),
        promotion_mode: String::from("enforce"),
        target_scope: String::from("rg-demo-01"),
        affected_resources: vec![String::from("res-01")],
        summary: String::from("Scenario EMERG-SINGLE-APPROVAL"),
        requested_by: String::from("operator-demo"),
        planned_start_utc: String::from("2026-12-04T06:00:00Z"),
        planned_end_utc: String::from("2026-12-04T07:00:00Z"),
        rollback_ref: String::from("rb-EMERG-SINGLE-APPROVAL"),
        idempotency_key: String::from("idem-EMERG-SINGLE-APPROVAL"),
        evidence_digest: String::from("sha256:0000000000000000"),
        quorum_required: 2,
        quorum_approved: 1,
        external_ticket_ref: None,
    };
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

    let meta = evaluate_deliberation_hot_meta("const-check", 4, 0, 4, 4, 0, 2);
    assert!(!meta.execution_authority);
}
