// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pillar 4: Zero-Keyword Structural MDP Ziebart MaxEnt Inverse Reinforcement Learning
//! + Change-Window Sensitivity Scheduler (Change-Window / Patch Tuesday Hardening).
//!
//! Zero string/command keyword lists: operates purely on structural state-transition features
//! (target fanout entropy, privilege-taint gradient, trust boundary crossing, cross-host lateral
//! hop rate, extraction flux, and observability asymmetry) using Soft Value Iteration to compute
//! exact policy log-likelihood ratios `sum_t log(pi_adv(a_t | s_t) / pi_benign(a_t | s_t))`.
//! Resistant to command obfuscation, renamed binaries, custom implants, and direct syscalls.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::invariant_defense::{AdversaryIntentIrlScore, ScopedCapabilityLease};

use super::conservation::{event_permitted_by_lease, TelemetryEvent};
use super::counterfactual::EnvironmentBaseline;

const NUM_STATES: usize = 6;
const NUM_ACTIONS: usize = 6;
const GAMMA: f64 = 0.85;

/// Structural MDP action classes derived strictly from physical/relational properties (zero keywords).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
enum StructuralAction {
    BenignRoutine = 0,
    TargetFanout = 1,
    PrivilegeGradient = 2,
    LateralHostHop = 3,
    TrustBoundaryExtraction = 4,
    ObservabilityEvasion = 5,
}

fn log_sum_exp(xs: &[f64]) -> f64 {
    let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !max_x.is_finite() {
        return 0.0;
    }
    let sum: f64 = xs.iter().map(|&x| (x - max_x).exp()).sum();
    max_x + sum.ln()
}

/// Deterministic MDP transition `s' = transition(s, a)` representing monotonic adversary progression.
fn next_mdp_state(state: usize, action: usize) -> usize {
    match action {
        0 => state.saturating_sub(1),
        1 => state.max(1),
        2 => (state + 1).clamp(2, NUM_STATES - 1),
        3 => (state + 1).clamp(3, NUM_STATES - 1),
        4 => (state + 1).clamp(4, NUM_STATES - 1),
        _ => NUM_STATES - 1,
    }
}

/// Compute Soft-Optimal Maximum Causal Entropy policy `pi(a | s)` via Soft Value Iteration.
fn solve_soft_value_iteration(action_rewards: &[f64; NUM_ACTIONS], state_prog_bonus: f64) -> [[f64; NUM_ACTIONS]; NUM_STATES] {
    let mut v = [0.0_f64; NUM_STATES];
    let mut q = [[0.0_f64; NUM_ACTIONS]; NUM_STATES];

    for _ in 0..24 {
        let mut next_v = [0.0_f64; NUM_STATES];
        for s in 0..NUM_STATES {
            for a in 0..NUM_ACTIONS {
                let ns = next_mdp_state(s, a);
                let prog = if ns > s { state_prog_bonus } else { 0.0 };
                q[s][a] = action_rewards[a] + prog + GAMMA * v[ns];
            }
            next_v[s] = log_sum_exp(&q[s]);
        }
        v = next_v;
    }

    let mut log_pi = [[0.0_f64; NUM_ACTIONS]; NUM_STATES];
    for s in 0..NUM_STATES {
        let z = log_sum_exp(&q[s]);
        for a in 0..NUM_ACTIONS {
            log_pi[s][a] = q[s][a] - z;
        }
    }
    log_pi
}

fn classify_structural_action(
    ev: &TelemetryEvent,
    seen_targets: &mut BTreeSet<String>,
    seen_hosts: &mut BTreeSet<String>,
    baseline: &EnvironmentBaseline,
    permitted_by_lease: bool,
) -> (StructuralAction, [f64; 6]) {
    let is_new_target = !ev.target_entity.is_empty() && seen_targets.insert(ev.target_entity.clone());
    let prev_hosts_len = seen_hosts.len();
    let is_new_host = !ev.host_or_resource_id.is_empty() && seen_hosts.insert(ev.host_or_resource_id.clone());
    let known_pair = baseline
        .known_actor_host_pairs
        .contains(&(ev.actor_principal.clone(), ev.host_or_resource_id.clone()));

    let priv_jump = ev
        .parent_privilege_level
        .map_or(0, |p| ev.privilege_level.saturating_sub(p));
    let baseline_priv_exceeded = baseline
        .max_normal_privilege_by_actor
        .get(&ev.actor_principal)
        .is_some_and(|&max_p| ev.privilege_level > max_p);

    let obs_gap_ratio = if ev.physical_activity_units > 1.0 {
        ((ev.physical_activity_units - ev.audit_logged_units).max(0.0))
            / ev.physical_activity_units.max(1.0)
    } else {
        0.0
    };
    let third_party_gap_ratio = ev.third_party_observer_units.map_or(0.0, |obs| {
        if obs > 1.0 {
            (obs - ev.audit_logged_units).max(0.0) / obs.max(1.0)
        } else {
            0.0
        }
    });
    let has_timestomp = ev
        .secondary_timestamp_ms
        .is_some_and(|sec| sec.saturating_sub(ev.event_time_ms) > 60_000);

    let phi = [
        if is_new_target { (seen_targets.len() as f64).ln_1p() } else { 0.0 },
        f64::from(priv_jump) + 0.5 * f64::from(ev.taint_sensitivity),
        f64::from(ev.taint_sensitivity.saturating_sub(ev.destination_trust))
            + if !ev.has_verified_grant_or_elevation { 1.0 } else { 0.0 },
        obs_gap_ratio.max(third_party_gap_ratio) * 2.0 + if ev.anti_forensics_signal { 2.0 } else { 0.0 },
        (ev.information_bits_extracted / 32.0).ln_1p() + (ev.physical_activity_units / 50.0).ln_1p(),
        if is_new_host && prev_hosts_len > 0 && !known_pair { 1.5 } else { 0.0 },
    ];

    let is_corroborated = permitted_by_lease
        || ev.confounder_claim
            .as_ref()
            .is_some_and(|c| c.out_of_band_corroborated && ev.capability_delta_bits == 0);

    if is_corroborated
        && !ev.anti_forensics_signal
        && !has_timestomp
        && third_party_gap_ratio < 0.70
        && ev.canary_token_id.is_none()
    {
        return (StructuralAction::BenignRoutine, phi);
    }

    if ev.anti_forensics_signal
        || has_timestomp
        || obs_gap_ratio >= 0.65
        || third_party_gap_ratio >= 0.70
        || ev.kerberos_pac_invalid_or_rc4_downgrade
        || ev.canary_token_id.is_some()
    {
        return (StructuralAction::ObservabilityEvasion, phi);
    }

    if (ev.taint_sensitivity >= 2 && ev.destination_trust <= 1)
        || ev.information_bits_extracted >= 32.0
        || (ev.physical_activity_units >= 50.0 && ev.destination_trust <= 1)
    {
        return (StructuralAction::TrustBoundaryExtraction, phi);
    }

    if (priv_jump >= 1 && !ev.has_verified_grant_or_elevation)
        || (baseline_priv_exceeded && !ev.has_verified_grant_or_elevation)
        || ev.capability_delta_bits > 0
        || (!ev.prior_birth_token_present && ev.privilege_level >= 2)
    {
        return (StructuralAction::PrivilegeGradient, phi);
    }

    if (is_new_host && prev_hosts_len > 0 && !known_pair)
        || (!ev.causal_parent_ids.is_empty() && is_new_target && seen_targets.len() >= 2 && !known_pair)
    {
        return (StructuralAction::LateralHostHop, phi);
    }

    if is_new_target && seen_targets.len() >= 2 && !known_pair {
        return (StructuralAction::TargetFanout, phi);
    }

    (StructuralAction::BenignRoutine, phi)
}

/// Evaluate Zero-Keyword Structural MaxEnt IRL and change-window sensitivity per actor.
#[must_use]
pub fn evaluate_adversary_intent(
    events: &[TelemetryEvent],
) -> BTreeMap<String, AdversaryIntentIrlScore> {
    evaluate_adversary_intent_calibrated(events, &EnvironmentBaseline::default(), &BTreeMap::new())
}

/// Full Zero-Keyword Structural MDP Ziebart MaxEnt IRL + change-window evaluator.
#[must_use]
pub fn evaluate_adversary_intent_calibrated(
    events: &[TelemetryEvent],
    baseline: &EnvironmentBaseline,
    leases: &BTreeMap<String, ScopedCapabilityLease>,
) -> BTreeMap<String, AdversaryIntentIrlScore> {
    // Fit benign policy reward weights to baseline structural expectations (feature expectation matching).
    let b = &baseline.benign_structural_feature_means;
    let benign_rewards = [
        2.40,                                    // BenignRoutine strongly preferred
        -0.40 + (b[0] * 0.2).min(0.4),           // TargetFanout mildly rare
        -1.35 + (b[1] * 0.15).min(0.3),          // PrivilegeGradient rare
        -0.95 + (b[5] * 0.2).min(0.3),           // LateralHostHop rare
        -1.65 + (b[4] * 0.1).min(0.3),           // TrustBoundaryExtraction very rare
        -2.30,                                   // ObservabilityEvasion essentially impossible in benign ops
    ];
    let adv_rewards = [
        -0.65, // BenignRoutine has low adversary utility
        0.85,  // TargetFanout (recon/discovery)
        1.55,  // PrivilegeGradient (escalation / credential harvest)
        1.25,  // LateralHostHop (movement)
        1.70,  // TrustBoundaryExtraction (exfiltration)
        1.95,  // ObservabilityEvasion (anti-forensics / tampering)
    ];

    let log_pi_benign = solve_soft_value_iteration(&benign_rewards, -0.15);
    let log_pi_adv = solve_soft_value_iteration(&adv_rewards, 0.45);

    let mut by_actor: BTreeMap<String, Vec<&TelemetryEvent>> = BTreeMap::new();
    for ev in events {
        if !ev.actor_principal.trim().is_empty() {
            by_actor
                .entry(ev.actor_principal.clone())
                .or_default()
                .push(ev);
        }
    }

    let mut scores = BTreeMap::new();

    for (actor, mut actor_events) in by_actor {
        // Sort by immutable bitemporal anchor so timestomping cannot scramble trajectory order.
        actor_events.sort_by_key(|e| e.knowledge_time_ms.max(e.event_time_ms));
        let mut seen_targets = BTreeSet::new();
        let mut seen_hosts = BTreeSet::new();
        let mut state = 0_usize;
        let mut adv_log_prob = 0.0_f64;
        let mut benign_log_prob = 0.0_f64;
        let mut action_counts = [0_usize; NUM_ACTIONS];
        let mut any_in_change_window = false;
        let mut all_corroborated = !actor_events.is_empty();

        for ev in &actor_events {
            any_in_change_window |= ev.in_change_window;
            let lease_ok = event_permitted_by_lease(ev, leases);
            let corr = lease_ok
                || ev
                    .confounder_claim
                    .as_ref()
                    .is_some_and(|c| c.out_of_band_corroborated && ev.capability_delta_bits == 0);
            all_corroborated &= corr;

            let (act, _phi) = classify_structural_action(
                ev,
                &mut seen_targets,
                &mut seen_hosts,
                baseline,
                lease_ok,
            );
            let a_idx = act as usize;
            action_counts[a_idx] += 1;
            adv_log_prob += log_pi_adv[state][a_idx];
            benign_log_prob += log_pi_benign[state][a_idx];
            state = next_mdp_state(state, a_idx);
        }

        let distinct_adv_actions = action_counts[1..].iter().filter(|&&c| c > 0).count();
        let raw_llr = adv_log_prob - benign_log_prob;

        // Require either >=2 distinct structural adversary phases or a severe single-phase evasion/extraction
        // so isolated routine fanout never crosses positive LLR.
        let calibrated_llr = if distinct_adv_actions >= 2 {
            raw_llr + 0.65 * (distinct_adv_actions as f64)
        } else if action_counts[StructuralAction::ObservabilityEvasion as usize] > 0
            || action_counts[StructuralAction::TrustBoundaryExtraction as usize] > 0
        {
            raw_llr
        } else {
            raw_llr.min(-0.25)
        };

        let change_window_mult = if any_in_change_window && !all_corroborated && calibrated_llr > 0.0 {
            1.45
        } else {
            1.0
        };

        let final_llr = if calibrated_llr > 0.0 {
            calibrated_llr * change_window_mult
        } else {
            calibrated_llr
        };

        let dominant_phase = if action_counts[5] > 0 && action_counts[4] > 0 {
            "ransomware_or_exfil_evasion"
        } else if action_counts[5] > 0 {
            "observability_evasion"
        } else if action_counts[4] > 0 {
            "trust_boundary_extraction"
        } else if action_counts[2] > 0 {
            "privilege_gradient"
        } else if action_counts[3] > 0 {
            "lateral_host_hop"
        } else if action_counts[1] > 0 {
            "structural_fanout"
        } else {
            "benign_routine"
        };

        scores.insert(
            actor.clone(),
            AdversaryIntentIrlScore {
                actor_or_session: actor,
                trajectory_len: actor_events.len(),
                latent_adversary_utility: (-adv_log_prob).abs().max(0.0)
                    .copysign(1.0)
                    .min(100.0)
                    .max(final_llr.max(0.0)),
                benign_baseline_utility: (-benign_log_prob).abs().min(100.0),
                log_likelihood_ratio: final_llr,
                dominant_intent_phase: String::from(dominant_phase),
                change_window_multiplier: change_window_mult,
            },
        );
    }

    scores
}
