// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pillar 5: Unsupervised Abductive Invariant Miner + 3-Way Counterfactual Self-Falsifier
//! + Adversarial Confounder Falsifier.
//!
//! Suppresses false positives on genuine maintenance / CI/CD / backup / Patch Tuesday and clock-skew noise,
//! while detecting attackers who spoof confounder labels or wipe logs.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::invariant_defense::{
    AdversaryIntentIrlScore, ClockSkewInterval, ConservationLawKind, ConservationViolationReceipt,
    CounterfactualFalsificationReceipt, ScopedCapabilityLease, TemporalOrdering,
};
use serde::{Deserialize, Serialize};

use super::conservation::{event_permitted_by_lease, TelemetryEvent};

/// Unsupervised per-tenant / per-corpus baseline invariants mined with Byzantine-Robust filtering
/// so slow adversarial baseline poisoning attempts are rejected and never weaken conservation laws.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentBaseline {
    pub known_actor_host_pairs: BTreeSet<(String, String)>,
    pub max_normal_privilege_by_actor: BTreeMap<String, u8>,
    pub baseline_betti_0: usize,
    pub baseline_betti_1: usize,
    pub baseline_mean_edge_weight: f64,
    /// Byzantine-robust trimmed structural feature expectations for Ziebart MaxEnt IRL (6 structural axes).
    #[serde(default)]
    pub benign_structural_feature_means: [f64; 6],
    /// Baseline H0 persistence diagram pairs `(birth, death)` for exact 1-Wasserstein comparison.
    #[serde(default)]
    pub baseline_persistence_h0: Vec<(f64, f64)>,
    /// Baseline H1 persistence diagram pairs `(birth, death)` for exact 1-Wasserstein comparison.
    #[serde(default)]
    pub baseline_persistence_h1: Vec<(f64, f64)>,
    /// Number of suspicious/poisoning events rejected during baseline mining (Byzantine-Robust audit).
    #[serde(default)]
    pub poisoning_rejected_count: usize,
}

fn is_poisoning_candidate(ev: &TelemetryEvent) -> bool {
    // Hard physical / security invariants can NEVER be relaxed by baseline learning!
    ev.anti_forensics_signal
        || ev.canary_token_id.is_some()
        || ev.kerberos_pac_invalid_or_rc4_downgrade
        || (ev.taint_sensitivity >= 2 && ev.destination_trust <= 1 && !ev.has_verified_grant_or_elevation)
        || (ev.parent_privilege_level.is_some_and(|p| ev.privilege_level > p + 1)
            && !ev.has_verified_grant_or_elevation)
        || ev.secondary_timestamp_ms
            .is_some_and(|sec| sec.saturating_sub(ev.event_time_ms) > 60_000)
        || ev.third_party_observer_units.is_some_and(|obs| {
            obs > 10.0 && (obs - ev.audit_logged_units).max(0.0) / obs >= 0.70
        })
}

impl EnvironmentBaseline {
    /// Mine Byzantine-Robust unsupervised baseline invariants from operational history.
    /// Rejects hard-violation/poisoning events and applies Huber/trimmed capping to edge weights.
    #[must_use]
    pub fn mine_from_benign_events(benign_events: &[TelemetryEvent]) -> Self {
        let mut out = Self::default();
        let mut clean_events: Vec<&TelemetryEvent> = Vec::with_capacity(benign_events.len());
        for ev in benign_events {
            if is_poisoning_candidate(ev) {
                out.poisoning_rejected_count += 1;
            } else {
                clean_events.push(ev);
            }
        }

        // Compute Huber upper cap (95th percentile of physical_activity_units) to prevent heavy-tail poisoning.
        let mut phys_vals: Vec<f64> = clean_events
            .iter()
            .map(|e| e.physical_activity_units.max(0.0))
            .collect();
        phys_vals.sort_by(f64::total_cmp);
        let huber_cap = if phys_vals.is_empty() {
            100.0
        } else {
            let idx = ((phys_vals.len() as f64) * 0.95) as usize;
            phys_vals[idx.min(phys_vals.len() - 1)].max(10.0)
        };

        let mut nodes = BTreeSet::new();
        let mut edges = BTreeSet::new();
        let mut weighted_edges: Vec<(String, String, f64)> = Vec::new();
        let mut weight_sum = 0.0_f64;
        let mut feat_sums = [0.0_f64; 6];

        for ev in &clean_events {
            let capped_phys = ev.physical_activity_units.clamp(0.0, huber_cap);
            out.known_actor_host_pairs
                .insert((ev.actor_principal.clone(), ev.host_or_resource_id.clone()));
            let entry = out
                .max_normal_privilege_by_actor
                .entry(ev.actor_principal.clone())
                .or_insert(0);
            *entry = (*entry).max(ev.privilege_level);

            // Accumulate structural features (zero keywords)
            let priv_grad = ev
                .parent_privilege_level
                .map_or(0.0, |p| f64::from(ev.privilege_level.saturating_sub(p)));
            let trust_cross = f64::from(ev.taint_sensitivity.saturating_sub(ev.destination_trust));
            let obs_gap = (capped_phys - ev.audit_logged_units).max(0.0).ln_1p();
            let flux = (ev.information_bits_extracted / 32.0).ln_1p() + (capped_phys / 50.0).ln_1p();
            feat_sums[0] += 0.1;
            feat_sums[1] += priv_grad + 0.5 * f64::from(ev.taint_sensitivity);
            feat_sums[2] += trust_cross;
            feat_sums[3] += obs_gap;
            feat_sums[4] += flux;
            feat_sums[5] += if ev.in_change_window { 0.25 } else { 0.0 };

            if !ev.actor_principal.is_empty() && !ev.target_entity.is_empty() {
                nodes.insert(ev.actor_principal.clone());
                nodes.insert(ev.target_entity.clone());
                let (a, b) = if ev.actor_principal <= ev.target_entity {
                    (ev.actor_principal.clone(), ev.target_entity.clone())
                } else {
                    (ev.target_entity.clone(), ev.actor_principal.clone())
                };
                if a != b && edges.insert((a.clone(), b.clone())) {
                    let w = 1.0 + capped_phys.ln_1p();
                    weight_sum += w;
                    weighted_edges.push((a, b, w));
                }
            }
        }

        if !clean_events.is_empty() {
            let n = clean_events.len() as f64;
            for (dst, s) in out.benign_structural_feature_means.iter_mut().zip(feat_sums) {
                *dst = s / n;
            }
        }

        let (b0, b1) = compute_graph_betti(&nodes, &edges);
        out.baseline_betti_0 = b0;
        out.baseline_betti_1 = b1;
        out.baseline_mean_edge_weight = if edges.is_empty() {
            0.0
        } else {
            weight_sum / (edges.len() as f64)
        };
        let (h0, h1) = super::topology_and_fusion::compute_filtration_persistence_diagrams(
            &nodes,
            &weighted_edges,
        );
        out.baseline_persistence_h0 = h0;
        out.baseline_persistence_h1 = h1;
        out
    }
}

pub(crate) fn compute_graph_betti(
    nodes: &BTreeSet<String>,
    edges: &BTreeSet<(String, String)>,
) -> (usize, usize) {
    if nodes.is_empty() {
        return (0, 0);
    }
    let idx_map: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut parent: Vec<usize> = (0..nodes.len()).collect();

    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }

    for (u, v) in edges {
        if let (Some(&iu), Some(&iv)) = (idx_map.get(u.as_str()), idx_map.get(v.as_str())) {
            let ru = find(&mut parent, iu);
            let rv = find(&mut parent, iv);
            if ru != rv {
                parent[ru] = rv;
            }
        }
    }

    let mut roots = BTreeSet::new();
    for i in 0..nodes.len() {
        roots.insert(find(&mut parent, i));
    }
    let betti_0 = roots.len();
    let betti_1 = edges.len().saturating_add(betti_0).saturating_sub(nodes.len());
    (betti_0, betti_1)
}

/// Run 3-Way Counterfactual Self-Falsification + Adversarial Confounder Falsification.
#[must_use]
pub fn falsify_campaign_counterfactually(
    campaign_events: &[&TelemetryEvent],
    receipts: &[ConservationViolationReceipt],
    irl_score: Option<&AdversaryIntentIrlScore>,
    twin_matched: bool,
    skew_map: &BTreeMap<String, ClockSkewInterval>,
    baseline: &EnvironmentBaseline,
) -> CounterfactualFalsificationReceipt {
    falsify_campaign_counterfactually_strict(
        campaign_events,
        receipts,
        irl_score,
        twin_matched,
        skew_map,
        baseline,
        &BTreeMap::new(),
    )
}

/// Full 3-Way Counterfactual Self-Falsification + Scoped Capability Lease + Compromised Signed Runner Falsifier.
#[must_use]
pub fn falsify_campaign_counterfactually_strict(
    campaign_events: &[&TelemetryEvent],
    receipts: &[ConservationViolationReceipt],
    irl_score: Option<&AdversaryIntentIrlScore>,
    twin_matched: bool,
    skew_map: &BTreeMap<String, ClockSkewInterval>,
    baseline: &EnvironmentBaseline,
    leases: &BTreeMap<String, ScopedCapabilityLease>,
) -> CounterfactualFalsificationReceipt {
    let default_skew = ClockSkewInterval::default();

    let all_permitted_by_lease = !campaign_events.is_empty()
        && campaign_events
            .iter()
            .all(|e| event_permitted_by_lease(e, leases));

    let any_lease_or_cap_delta_breach = campaign_events.iter().any(|e| {
        let lease_claimed_but_violated = e
            .scoped_lease_id
            .as_deref()
            .is_some_and(|lid| leases.contains_key(lid) && !event_permitted_by_lease(e, leases));
        let signed_runner_cap_delta = e
            .confounder_claim
            .as_ref()
            .is_some_and(|c| c.out_of_band_corroborated)
            && e.capability_delta_bits > 0
            && (e.taint_sensitivity >= 2 || e.destination_trust <= 1 || e.anti_forensics_signal);
        lease_claimed_but_violated || signed_runner_cap_delta
    });

    let confounder_claim_present = campaign_events
        .iter()
        .any(|e| e.confounder_claim.is_some() || e.scoped_lease_id.is_some());
    let all_corroborated_out_of_band = !any_lease_or_cap_delta_breach
        && (all_permitted_by_lease
            || (!campaign_events.is_empty()
                && campaign_events.iter().all(|e| {
                    e.confounder_claim
                        .as_ref()
                        .is_some_and(|c| c.out_of_band_corroborated)
                })));

    let has_hard_conservation = !receipts.is_empty();
    let has_canary_hit = campaign_events
        .iter()
        .any(|e| e.canary_token_id.as_deref().is_some_and(|c| !c.trim().is_empty()));
    let has_anti_forensics_or_residual = receipts.iter().any(|r| {
        matches!(
            r.law,
            ConservationLawKind::PhysicalLogResidual
                | ConservationLawKind::CrossObserverPhysicalConservation
        )
    }) || campaign_events.iter().any(|e| e.anti_forensics_signal);
    let has_timestomp_or_forged_ticket = receipts.iter().any(|r| {
        matches!(
            r.law,
            ConservationLawKind::NoMiracleBitemporalCausality
                | ConservationLawKind::InformationFlowNonInterference
                | ConservationLawKind::InformationExtractionBudget
        )
    });
    let irl_positive = irl_score.is_some_and(|s| s.log_likelihood_ratio > 0.0);

    // Check 1: Benign footprint counterfactual + Adversarial Confounder Falsifier
    // Genuine DR/migration/CI/Backup verified by Scoped Capability Lease or out-of-band attestation
    // WITHOUT hard conservation breaches, canary hits, or capability-delta departure -> PROVEN_BENIGN (0% FP).
    let confounder_out_of_band_verified = all_corroborated_out_of_band
        && !has_canary_hit
        && !has_anti_forensics_or_residual
        && !has_timestomp_or_forged_ticket
        && !has_hard_conservation;

    // Confounder spoofing / Compromised Signed Runner:
    // Either self-declared label lacks attestation OR a signed runner breached its Scoped Lease / Capability-Delta!
    let confounder_spoofing_detected = (confounder_claim_present && !all_corroborated_out_of_band
        && (has_hard_conservation || irl_positive || twin_matched || any_lease_or_cap_delta_breach))
        || any_lease_or_cap_delta_breach;

    // Also check mined baseline invariants: if actor stayed within known actor-host baseline AND
    // within max normal privilege AND no conservation violation AND no multi-phase IRL -> benign!
    let within_mined_baseline = !campaign_events.is_empty()
        && !has_hard_conservation
        && !irl_positive
        && !twin_matched
        && campaign_events.iter().all(|e| {
            let pair_known = baseline
                .known_actor_host_pairs
                .contains(&(e.actor_principal.clone(), e.host_or_resource_id.clone()));
            let priv_ok = baseline
                .max_normal_privilege_by_actor
                .get(&e.actor_principal)
                .is_some_and(|&max_p| e.privilege_level <= max_p);
            pair_known && priv_ok
        });

    let expected_benign_footprint_rejected =
        !confounder_out_of_band_verified && !within_mined_baseline;

    // Check 2: Causal hole / residual counterfactual
    let causal_hole_or_residual_confirmed =
        has_anti_forensics_or_residual || has_hard_conservation || twin_matched || irl_positive;

    // Check 3: Time-reversal asymmetry counterfactual (strictly clock-skew aware)
    let event_by_id: BTreeMap<&str, &TelemetryEvent> = campaign_events
        .iter()
        .map(|e| (e.event_id.as_str(), *e))
        .collect();
    let mut causal_edges_checked = 0_usize;
    let mut strictly_ordered_edges = 0_usize;
    let mut skew_ambiguous_edges = 0_usize;

    for ev in campaign_events {
        let host_sk = skew_map
            .get(&ev.host_or_resource_id)
            .unwrap_or(&default_skew);
        for pid in &ev.causal_parent_ids {
            if let Some(parent_ev) = event_by_id.get(pid.as_str()) {
                let p_sk = skew_map
                    .get(&parent_ev.host_or_resource_id)
                    .unwrap_or(&default_skew);
                causal_edges_checked += 1;
                match p_sk.compare_timestamps(parent_ev.event_time_ms, ev.event_time_ms, host_sk) {
                    TemporalOrdering::StrictlyBefore | TemporalOrdering::StrictlyAfter => {
                        strictly_ordered_edges += 1;
                    }
                    TemporalOrdering::AmbiguousWithinSkew => {
                        skew_ambiguous_edges += 1;
                    }
                }
            }
        }
    }

    // If causal links exist and ALL of them fall inside the clock-skew ambiguity band with NO
    // non-temporal violation (non-interference, capability jump, timestomp, anti-forensics, IRL),
    // time-reversal asymmetry fails -> prevent skew-induced FP!
    let has_non_temporal_evidence = receipts.iter().any(|r| {
        matches!(
            r.law,
            ConservationLawKind::InformationFlowNonInterference
                | ConservationLawKind::CapabilityMonotonicity
                | ConservationLawKind::PhysicalLogResidual
        )
    }) || has_timestomp_or_forged_ticket
        || irl_positive
        || twin_matched;

    let time_reversal_asymmetry_holds = !(causal_edges_checked > 0
        && strictly_ordered_edges == 0
        && skew_ambiguous_edges == causal_edges_checked
        && !has_non_temporal_evidence);

    let verdict_survived = !confounder_out_of_band_verified
        && expected_benign_footprint_rejected
        && causal_hole_or_residual_confirmed
        && time_reversal_asymmetry_holds
        && (has_hard_conservation || irl_positive || twin_matched);

    let rationale = if confounder_out_of_band_verified {
        String::from("Refuted as benign: out-of-band corroborated operational confounder with zero conservation violations")
    } else if confounder_spoofing_detected {
        String::from("Confounder spoofing falsified: self-declared operational label lacks out-of-band attestation and violates conservation/IRL invariants")
    } else if !time_reversal_asymmetry_holds {
        String::from("Temporal ordering lies strictly inside combined host clock-skew uncertainty; attack claim withheld")
    } else if verdict_survived {
        String::from("Attack hypothesis survived 3-way counterfactual falsification (benign footprint rejected, residual/invariant confirmed, temporal asymmetry valid)")
    } else {
        String::from("Insufficient non-benign invariant breach; suppressed as benign baseline")
    };

    CounterfactualFalsificationReceipt {
        expected_benign_footprint_rejected,
        causal_hole_or_residual_confirmed,
        time_reversal_asymmetry_holds,
        confounder_claim_present,
        confounder_out_of_band_verified,
        confounder_spoofing_detected,
        verdict_survived,
        rationale,
    }
}
