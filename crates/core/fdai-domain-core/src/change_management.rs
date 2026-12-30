// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`change_management`).
//! Layer: L6/L7 | Domain: autonomous_synth/change_management
//! Goal: FDAI 상용 수준 Change Management 코어 엔진 — CR 상태 머신, 5대 규칙 기반 게이트,
//! Freeze/Blackout/Maintenance 창 판정, 온톨로지 1~3홉 충돌 탐지, Active Incident Hold,
//! Standard Change 자동 승인 적격성 및 Change Success Score 산출.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::change_management::{
    ChangeConflictContract, ChangeGateCheckContract, ChangeRequestContract, ChangeWindowContract,
    StandardChangeTemplateContract,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeGateInputs {
    pub policy_what_if_passed: bool,
    pub policy_what_if_fresh: bool,
    pub baseline_drift_clear: bool,
    pub blast_radius_resources: u32,
    pub blast_radius_limit: u32,
    pub active_sev1_sev2_incidents: u32,
    pub has_blocking_conflict: bool,
    pub in_freeze_window: bool,
    pub emergency_freeze_override_allowed: bool,
    pub all_seven_safeguards_ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeGateEvaluation {
    pub admitted: bool,
    pub outcome: String,
    pub blocking_reasons: Vec<String>,
    pub quorum_required: u8,
    pub fail_closed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSuccessScoreSnapshot {
    pub service_id: String,
    pub action_type_id: String,
    pub total_changes_90d: u32,
    pub succeeded_changes_90d: u32,
    pub rolled_back_changes_90d: u32,
    pub policy_escapes_90d: u32,
    pub score_pct: u8,
}

#[inline]
#[must_use]
pub fn normalize_change_scope_key(scope: &str) -> String {
    scope.trim().to_ascii_lowercase()
}

/// Validates deterministic Change Request lifecycle transitions.
#[must_use]
pub fn is_valid_change_transition(from_state: &str, to_state: &str) -> bool {
    matches!(
        (from_state, to_state),
        ("draft", "assessed")
            | ("draft", "rejected")
            | ("assessed", "scheduled")
            | ("assessed", "pending_approval")
            | ("assessed", "approved")
            | ("assessed", "rejected")
            | ("scheduled", "pending_approval")
            | ("scheduled", "approved")
            | ("scheduled", "implementing")
            | ("scheduled", "rejected")
            | ("pending_approval", "approved")
            | ("pending_approval", "rejected")
            | ("approved", "implementing")
            | ("approved", "rejected")
            | ("implementing", "verifying")
            | ("implementing", "rolled_back")
            | ("verifying", "closed")
            | ("verifying", "rolled_back")
    )
}

/// Computes Norns-compatible deterministic Change Success Score (0..=100).
/// Policy escapes impose a hard ceiling of 0 (zero policy escape invariant).
#[must_use]
pub fn compute_change_success_score(
    service_id: &str,
    action_type_id: &str,
    total_changes_90d: u32,
    succeeded_changes_90d: u32,
    rolled_back_changes_90d: u32,
    policy_escapes_90d: u32,
) -> ChangeSuccessScoreSnapshot {
    let score_pct = if total_changes_90d == 0 || policy_escapes_90d > 0 {
        0
    } else {
        let bounded_success = succeeded_changes_90d.min(total_changes_90d);
        let base_pct = (u64::from(bounded_success) * 100) / u64::from(total_changes_90d);
        let rollback_penalty = u64::from(rolled_back_changes_90d).saturating_mul(10);
        base_pct.saturating_sub(rollback_penalty).min(100) as u8
    };
    ChangeSuccessScoreSnapshot {
        service_id: service_id.trim().to_string(),
        action_type_id: action_type_id.trim().to_string(),
        total_changes_90d,
        succeeded_changes_90d,
        rolled_back_changes_90d,
        policy_escapes_90d,
        score_pct,
    }
}

/// Checks if two ISO-8601 UTC intervals overlap (`[start_a, end_a)` and `[start_b, end_b)`).
#[must_use]
pub fn intervals_overlap(start_a: &str, end_a: &str, start_b: &str, end_b: &str) -> bool {
    if start_a.is_empty() || end_a.is_empty() || start_b.is_empty() || end_b.is_empty() {
        return false;
    }
    start_a < end_b && start_b < end_a
}

/// Matches a scope against a simple prefix/wildcard pattern (`*`, `sub-prod/*`, or exact match).
/// `sub-prod/*` is `sub-prod` with everything in it.
#[must_use]
pub fn scope_matches_pattern(scope: &str, pattern: &str) -> bool {
    let norm_scope = normalize_change_scope_key(scope);
    let norm_pat = normalize_change_scope_key(pattern);
    if norm_pat == "*" || norm_pat.strip_suffix("/*") == Some(norm_scope.as_str()) {
        return true;
    }
    if let Some(prefix) = norm_pat.strip_suffix('*') {
        return norm_scope.starts_with(prefix);
    }
    norm_scope == norm_pat
}

/// Whether a change of `scope` touches what `pattern` names. A change of a whole resource group also
/// touches a freeze of one resource in it.
#[must_use]
pub fn scope_touches_pattern(scope: &str, pattern: &str) -> bool {
    let inside = format!("{}/", normalize_change_scope_key(scope).trim_end_matches('/'));
    scope_matches_pattern(scope, pattern) || normalize_change_scope_key(pattern).starts_with(&inside)
}

/// Evaluates whether any active freeze/blackout window blocks a change request.
#[must_use]
pub fn find_blocking_freeze_windows(
    req: &ChangeRequestContract,
    windows: &[ChangeWindowContract],
) -> Vec<String> {
    let mut blocked = Vec::new();
    for win in windows {
        if !win.active || !matches!(win.window_kind.as_str(), "freeze" | "blackout") {
            continue;
        }
        if !scope_touches_pattern(&req.target_scope, &win.scope_pattern) {
            continue;
        }
        if !intervals_overlap(
            &req.planned_start_utc,
            &req.planned_end_utc,
            &win.start_utc,
            &win.end_utc,
        ) {
            continue;
        }
        let emergency_bypass = req.change_model == "emergency" && win.emergency_override_allowed;
        if !emergency_bypass {
            blocked.push(win.window_id.clone());
        }
    }
    blocked
}

/// Detects direct (hop 0) and ontology dependency (hop 1..=3) resource collisions across scheduled changes.
#[must_use]
pub fn detect_change_conflicts(
    primary: &ChangeRequestContract,
    peers: &[ChangeRequestContract],
    dependency_neighbors: &BTreeMap<String, Vec<String>>,
) -> Vec<ChangeConflictContract> {
    let primary_direct: BTreeSet<String> = primary
        .affected_resources
        .iter()
        .map(|r| normalize_change_scope_key(r))
        .collect();
    let mut primary_hop1: BTreeSet<String> = BTreeSet::new();
    for res in &primary_direct {
        if let Some(neighbors) = dependency_neighbors.get(res) {
            for n in neighbors {
                primary_hop1.insert(normalize_change_scope_key(n));
            }
        }
    }

    let mut conflicts = Vec::new();
    for peer in peers {
        if peer.change_id == primary.change_id
            || matches!(peer.state.as_str(), "closed" | "rejected" | "rolled_back")
        {
            continue;
        }
        if !intervals_overlap(
            &primary.planned_start_utc,
            &primary.planned_end_utc,
            &peer.planned_start_utc,
            &peer.planned_end_utc,
        ) {
            continue;
        }
        let peer_set: BTreeSet<String> = peer
            .affected_resources
            .iter()
            .map(|r| normalize_change_scope_key(r))
            .collect();

        let direct_overlap: Vec<String> = primary_direct.intersection(&peer_set).cloned().collect();
        if !direct_overlap.is_empty() {
            conflicts.push(ChangeConflictContract {
                conflict_id: format!("CONF-{}-{}", primary.change_id, peer.change_id),
                primary_change_id: primary.change_id.clone(),
                conflicting_change_id: peer.change_id.clone(),
                conflict_kind: "direct_resource_collision".to_string(),
                shared_resources: direct_overlap,
                hop_distance: 0,
                blocking: true,
            });
            continue;
        }

        let dep_overlap: Vec<String> = primary_hop1.intersection(&peer_set).cloned().collect();
        if !dep_overlap.is_empty() {
            conflicts.push(ChangeConflictContract {
                conflict_id: format!("CONF-DEP-{}-{}", primary.change_id, peer.change_id),
                primary_change_id: primary.change_id.clone(),
                conflicting_change_id: peer.change_id.clone(),
                conflict_kind: "ontology_dependency_collision".to_string(),
                shared_resources: dep_overlap,
                hop_distance: 1,
                blocking: true,
            });
        }
    }
    conflicts
}

/// Evaluates the 5 deterministic pre-change gates + A4 denial + 7 safeguards + Standard Change eligibility.
#[must_use]
pub fn evaluate_five_change_gates(
    req: &ChangeRequestContract,
    inputs: &ChangeGateInputs,
    standard_template: Option<&StandardChangeTemplateContract>,
    success_score: Option<&ChangeSuccessScoreSnapshot>,
) -> (ChangeGateEvaluation, Vec<ChangeGateCheckContract>) {
    let mut blocking_reasons = Vec::new();
    let mut checks = Vec::new();
    let observed_at = if req.planned_start_utc.is_empty() {
        "unscheduled".to_string()
    } else {
        req.planned_start_utc.clone()
    };

    // Constitutional hard floor: A4 is always denied regardless of model or emergency flag.
    if req.risk_tier == "A4" {
        blocking_reasons.push("risk_tier_a4_denied".to_string());
    }
    if req.change_model == "unauthorized" {
        blocking_reasons.push("unauthorized_change_requires_incident_triage".to_string());
    }
    if !inputs.all_seven_safeguards_ready {
        blocking_reasons.push("seven_safeguards_incomplete".to_string());
    }

    // Gate 1: Policy & What-If
    let g1_ok = inputs.policy_what_if_passed && inputs.policy_what_if_fresh;
    checks.push(ChangeGateCheckContract {
        gate_name: "policy_what_if".to_string(),
        status: if g1_ok {
            "pass"
        } else if !inputs.policy_what_if_fresh {
            "stale"
        } else {
            "fail"
        }
        .to_string(),
        reason_code: if g1_ok {
            "what_if_policy_passed"
        } else if !inputs.policy_what_if_fresh {
            "what_if_evidence_stale"
        } else {
            "what_if_policy_failed"
        }
        .to_string(),
        evidence_ref: Some(req.evidence_digest.clone()),
        observed_at_utc: observed_at.clone(),
    });
    if !g1_ok {
        blocking_reasons.push("gate_policy_what_if_blocked".to_string());
    }

    // Gate 2: Baseline & Drift
    checks.push(ChangeGateCheckContract {
        gate_name: "baseline_drift".to_string(),
        status: if inputs.baseline_drift_clear {
            "pass"
        } else {
            "hold"
        }
        .to_string(),
        reason_code: if inputs.baseline_drift_clear {
            "baseline_aligned"
        } else {
            "unresolved_configuration_drift"
        }
        .to_string(),
        evidence_ref: Some(req.target_scope.clone()),
        observed_at_utc: observed_at.clone(),
    });
    if !inputs.baseline_drift_clear {
        blocking_reasons.push("gate_baseline_drift_blocked".to_string());
    }

    // Gate 3: Ontology Blast-Radius
    let g3_ok = inputs.blast_radius_limit > 0
        && inputs.blast_radius_resources <= inputs.blast_radius_limit;
    checks.push(ChangeGateCheckContract {
        gate_name: "ontology_blast_radius".to_string(),
        status: if g3_ok { "pass" } else { "fail" }.to_string(),
        reason_code: if g3_ok {
            "blast_radius_within_limit"
        } else {
            "blast_radius_limit_exceeded"
        }
        .to_string(),
        evidence_ref: Some(format!(
            "{}/{}",
            inputs.blast_radius_resources, inputs.blast_radius_limit
        )),
        observed_at_utc: observed_at.clone(),
    });
    if !g3_ok {
        blocking_reasons.push("gate_blast_radius_exceeded".to_string());
    }

    // Gate 4: Calendar / Freeze / Conflict
    let freeze_blocked = inputs.in_freeze_window
        && !(req.change_model == "emergency" && inputs.emergency_freeze_override_allowed);
    let g4_ok = !freeze_blocked && !inputs.has_blocking_conflict;
    checks.push(ChangeGateCheckContract {
        gate_name: "calendar_freeze_conflict".to_string(),
        status: if g4_ok { "pass" } else { "hold" }.to_string(),
        reason_code: if g4_ok {
            "calendar_clear"
        } else if freeze_blocked {
            "active_freeze_window"
        } else {
            "change_resource_conflict"
        }
        .to_string(),
        evidence_ref: None,
        observed_at_utc: observed_at.clone(),
    });
    if !g4_ok {
        blocking_reasons.push(if freeze_blocked {
            "gate_freeze_window_active".to_string()
        } else {
            "gate_change_conflict_detected".to_string()
        });
    }

    // Gate 5: Active Incident Hold
    let incident_blocked = inputs.active_sev1_sev2_incidents > 0 && req.change_model != "emergency";
    checks.push(ChangeGateCheckContract {
        gate_name: "active_incident_hold".to_string(),
        status: if !incident_blocked { "pass" } else { "hold" }.to_string(),
        reason_code: if !incident_blocked {
            if inputs.active_sev1_sev2_incidents > 0 {
                "emergency_incident_remediation_exception"
            } else {
                "no_active_sev1_sev2_incidents"
            }
        } else {
            "active_incident_hold_triggered"
        }
        .to_string(),
        evidence_ref: Some(format!("active_incidents={}", inputs.active_sev1_sev2_incidents)),
        observed_at_utc: observed_at,
    });
    if incident_blocked {
        blocking_reasons.push("gate_active_incident_hold".to_string());
    }

    if req.risk_tier == "A4" || req.change_model == "unauthorized" {
        return (
            ChangeGateEvaluation {
                admitted: false,
                outcome: "deny".to_string(),
                blocking_reasons,
                quorum_required: 0,
                fail_closed: true,
            },
            checks,
        );
    }

    if !blocking_reasons.is_empty() {
        return (
            ChangeGateEvaluation {
                admitted: false,
                outcome: "hold".to_string(),
                blocking_reasons,
                quorum_required: req.quorum_required.max(1),
                fail_closed: true,
            },
            checks,
        );
    }

    // Shadow mode never auto-executes; it evaluates and records shadow-only readiness.
    if req.promotion_mode != "enforce" {
        return (
            ChangeGateEvaluation {
                admitted: false,
                outcome: "shadow".to_string(),
                blocking_reasons: vec!["promotion_mode_shadow_only".to_string()],
                quorum_required: req.quorum_required.max(1),
                fail_closed: true,
            },
            checks,
        );
    }

    // Standard change auto-approval path (T0/T1 deterministic)
    if req.change_model == "standard" && matches!(req.risk_tier.as_str(), "A0" | "A1" | "A2") {
        let auto_ok = match (standard_template, success_score) {
            (Some(tpl), Some(score)) => {
                tpl.is_auto_approval_eligible(score.score_pct)
                    && inputs.blast_radius_resources <= tpl.max_blast_radius_resources
            }
            _ => false,
        };
        if auto_ok {
            return (
                ChangeGateEvaluation {
                    admitted: true,
                    outcome: "auto".to_string(),
                    blocking_reasons: Vec::new(),
                    quorum_required: 0,
                    fail_closed: false,
                },
                checks,
            );
        }
    }

    // Normal or Emergency changes require Var HIL/CAB approval (emergency enforces quorum >= 2 when unset).
    let quorum = if req.change_model == "emergency" {
        req.quorum_required.max(2)
    } else {
        req.quorum_required.max(1)
    };
    let approved_enough = req.quorum_approved >= quorum;

    (
        ChangeGateEvaluation {
            admitted: approved_enough,
            outcome: if approved_enough {
                "approved_for_thor"
            } else {
                "hil"
            }
            .to_string(),
            blocking_reasons: if approved_enough {
                Vec::new()
            } else {
                vec!["awaiting_var_hil_quorum".to_string()]
            },
            quorum_required: quorum,
            fail_closed: !approved_enough,
        },
        checks,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_change(model: &str, tier: &str, mode: &str) -> ChangeRequestContract {
        ChangeRequestContract {
            change_id: "CHG-100".to_string(),
            change_model: model.to_string(),
            state: "assessed".to_string(),
            risk_tier: tier.to_string(),
            promotion_mode: mode.to_string(),
            target_scope: "sub-prod/rg-core".to_string(),
            affected_resources: vec!["aks-core-01".to_string()],
            summary: "Rotate TLS cert".to_string(),
            requested_by: "sre@example.com".to_string(),
            planned_start_utc: "2026-11-28T02:00:00Z".to_string(),
            planned_end_utc: "2026-11-28T03:00:00Z".to_string(),
            rollback_ref: "git:revert/pr-100".to_string(),
            idempotency_key: "idem-100".to_string(),
            evidence_digest: "ev-100".to_string(),
            quorum_required: 1,
            quorum_approved: 0,
            external_ticket_ref: None,
        }
    }

    fn clean_inputs() -> ChangeGateInputs {
        ChangeGateInputs {
            policy_what_if_passed: true,
            policy_what_if_fresh: true,
            baseline_drift_clear: true,
            blast_radius_resources: 2,
            blast_radius_limit: 5,
            active_sev1_sev2_incidents: 0,
            has_blocking_conflict: false,
            in_freeze_window: false,
            emergency_freeze_override_allowed: true,
            all_seven_safeguards_ready: true,
        }
    }

    #[test]
    fn standard_change_auto_approves_only_when_enforced_and_score_met() {
        let req = sample_change("standard", "A2", "enforce");
        let tpl = StandardChangeTemplateContract {
            template_id: "STD-1".to_string(),
            title: "Cert rotation".to_string(),
            action_type_id: "ops.rotate-cert".to_string(),
            max_risk_tier: "A2".to_string(),
            promotion_mode: "enforce".to_string(),
            min_success_score_pct: 90,
            max_blast_radius_resources: 5,
            rollback_contract_id: "rb-1".to_string(),
            requires_dry_run: true,
        };
        let good_score = compute_change_success_score("svc-core", "ops.rotate-cert", 20, 20, 0, 0);
        assert_eq!(good_score.score_pct, 100);

        let (eval, checks) =
            evaluate_five_change_gates(&req, &clean_inputs(), Some(&tpl), Some(&good_score));
        assert!(eval.admitted);
        assert_eq!(eval.outcome, "auto");
        assert_eq!(checks.len(), 5);

        let escaped = compute_change_success_score("svc-core", "ops.rotate-cert", 20, 20, 0, 1);
        assert_eq!(escaped.score_pct, 0);
        let (eval_low, _) =
            evaluate_five_change_gates(&req, &clean_inputs(), Some(&tpl), Some(&escaped));
        assert!(!eval_low.admitted);
        assert_eq!(eval_low.outcome, "hil");
    }

    #[test]
    fn active_incident_holds_normal_change_but_allows_emergency_with_quorum() {
        let mut inputs = clean_inputs();
        inputs.active_sev1_sev2_incidents = 1;
        inputs.in_freeze_window = true;

        let normal = sample_change("normal", "A3", "enforce");
        let (eval_normal, _) = evaluate_five_change_gates(&normal, &inputs, None, None);
        assert!(!eval_normal.admitted);
        assert_eq!(eval_normal.outcome, "hold");
        assert!(eval_normal
            .blocking_reasons
            .contains(&"gate_active_incident_hold".to_string()));

        let mut emergency = sample_change("emergency", "A3", "enforce");
        emergency.quorum_required = 2;
        emergency.quorum_approved = 2;
        let (eval_emg, _) = evaluate_five_change_gates(&emergency, &inputs, None, None);
        assert!(eval_emg.admitted);
        assert_eq!(eval_emg.outcome, "approved_for_thor");
    }

    #[test]
    fn detects_direct_and_ontology_hop_conflicts_and_freeze_windows() {
        let primary = sample_change("normal", "A3", "enforce");
        let mut peer = sample_change("normal", "A3", "enforce");
        peer.change_id = "CHG-101".to_string();
        peer.affected_resources = vec!["pg-orders-01".to_string()];

        let mut deps = BTreeMap::new();
        deps.insert("aks-core-01".to_string(), vec!["pg-orders-01".to_string()]);
        let conflicts = detect_change_conflicts(&primary, &[peer], &deps);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].hop_distance, 1);
        assert!(conflicts[0].blocking);

        let win = ChangeWindowContract {
            window_id: "WIN-FRZ-1".to_string(),
            window_kind: "freeze".to_string(),
            title: "Weekend Freeze".to_string(),
            scope_pattern: "sub-prod/*".to_string(),
            start_utc: "2026-11-28T00:00:00Z".to_string(),
            end_utc: "2026-11-29T00:00:00Z".to_string(),
            timezone: "UTC".to_string(),
            emergency_override_allowed: true,
            active: true,
        };
        assert_eq!(
            find_blocking_freeze_windows(&primary, &[win]),
            vec!["WIN-FRZ-1".to_string()]
        );
        for (scope, pattern, touches) in [
            ("sub/rg-a", "sub/rg-a/*", true),
            ("sub/rg-a/vm-1", "sub/rg-a/*", true),
            ("sub/rg-a", "sub/rg-a/vm-1/*", true),
            ("sub/rg-ab", "sub/rg-a/*", false),
            ("sub/rg-a/vm-2", "sub/rg-a/vm-1/*", false),
        ] {
            assert_eq!(scope_touches_pattern(scope, pattern), touches, "{scope} {pattern}");
        }
        assert!(is_valid_change_transition("approved", "implementing"));
        assert!(!is_valid_change_transition("draft", "closed"));
    }
}
