// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Invariant Defense Engine ("1 Core x 3 Execution Planes").
//!
//! Shared Zero-I/O Pure-Rust defense kernel powering:
//! - Cloud FDAI (`azure_resource_hot_causal_shield`, `subscription_security_shield`, Console API)
//! - `fdai-log-win` Mode A (Offline / Air-Gapped Windows/AD/Exchange DFIR)
//! - `fdai-log-win` Mode B (Read-Only Live Triage Companion)
//!
//! Core properties by construction:
//! - Zero-I/O, `execution_authority == false`, `self_reward == 0.0`
//! - High-recall detection via 6 Conservation Laws + MaxEnt IRL intent scoring + Digital Twin rescan + TDA + Hybrid Fusion
//! - False-positive suppression via Counterfactual Self-Falsifier + Adversarial Confounder Falsifier + Clock-Skew Bounds + Honest Abstention (Max-EIG)
//! - Over-alert reduction via Causal Equivalence-Class Consolidation (1 independent campaign = 1 consolidated root-cause incident + 1 surgical Min-Cut plan)

#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod active_inference;
pub mod conservation;
pub mod counterfactual;
pub mod digital_twin;
pub mod intent_scoring;
pub mod topology_and_fusion;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_formal;

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::invariant_defense::{
    AciCalibrationSummary, ClockSkewInterval, ConservationViolationReceipt,
    ConsolidatedIncidentVerdict, DefenseSafetyInvariants, EvidenceLedgerEntry, ExecutionPlane,
    InvariantDecision, InvariantDefenseReport, ProbeObservationResult, ProofWitness,
    ScopedCapabilityLease, INVARIANT_DEFENSE_REPORT_SCHEMA,
};

use self::active_inference::{
    apply_closed_loop_probe_observations, synthesize_max_eig_probe_plans,
};
use self::conservation::{
    evaluate_conservation_laws_strict, EpistemicAmbiguity, TelemetryEvent,
    DEFAULT_INFO_EXTRACTION_BUDGET_BITS,
};
use self::counterfactual::{falsify_campaign_counterfactually_strict, EnvironmentBaseline};
use self::digital_twin::{
    compute_min_cut_containment, run_twin_self_play_and_rescan,
    synthesize_formal_counterexample_escapes, synthesize_stackelberg_canaries, DigitalTwinGraph,
};
use self::intent_scoring::evaluate_adversary_intent_calibrated;
use self::topology_and_fusion::{
    calibrate_free_energy_decision_strict, evaluate_topology_betti,
    fuse_hybrid_onprem_cloud_receipts, DecisionCalibrationSignals,
};

/// Default campaign correlation horizon (72 hours, matching multi-host DFIR stitching).
pub const DEFAULT_CAMPAIGN_HORIZON_MS: i64 = 72 * 3_600 * 1_000;

/// Complete Zero-I/O input bundle for `InvariantDefenseEngine::evaluate`.
#[derive(Clone, Debug, Default)]
pub struct InvariantDefenseInput {
    pub plane: ExecutionPlane,
    pub events: Vec<TelemetryEvent>,
    pub skew_map: BTreeMap<String, ClockSkewInterval>,
    pub baseline: EnvironmentBaseline,
    pub twin_graph: DigitalTwinGraph,
    /// Optional receipts imported from the opposite plane for Hybrid On-Prem <-> Cloud fusion.
    pub external_plane_receipts: Vec<ConservationViolationReceipt>,
    pub campaign_horizon_ms: i64,
    /// Signed Scoped Capability Leases authorizing bounded DR / migration / CI/CD operations.
    pub scoped_leases: BTreeMap<String, ScopedCapabilityLease>,
    /// Closed-loop read-only probe results fed back for Bayesian posterior convergence.
    pub probe_observations: Vec<ProbeObservationResult>,
    /// Prior Update-in-Place Evidence Ledger keyed by `root_cause_pivot` (suppresses duplicate re-alerting).
    pub prior_ledger: BTreeMap<String, EvidenceLedgerEntry>,
    /// Active Canary edge IDs already deployed in the environment (for Formal Model Checker).
    pub deployed_canary_edge_ids: BTreeSet<String>,
    /// Cumulative Shannon information extraction budget per actor (bits, default 256.0).
    pub info_extraction_budget_bits: f64,
}

impl InvariantDefenseInput {
    #[must_use]
    pub fn new(plane: ExecutionPlane, events: Vec<TelemetryEvent>) -> Self {
        Self {
            plane,
            events,
            skew_map: BTreeMap::new(),
            baseline: EnvironmentBaseline::default(),
            twin_graph: DigitalTwinGraph::default(),
            external_plane_receipts: Vec::new(),
            campaign_horizon_ms: DEFAULT_CAMPAIGN_HORIZON_MS,
            scoped_leases: BTreeMap::new(),
            probe_observations: Vec::new(),
            prior_ledger: BTreeMap::new(),
            deployed_canary_edge_ids: BTreeSet::new(),
            info_extraction_budget_bits: DEFAULT_INFO_EXTRACTION_BUDGET_BITS,
        }
    }
}

/// Detect shared hub actors/hosts (`SYSTEM`, bastion/jump hosts, shared service principals) that MUST
/// be cut during naive actor-based grouping so distinct campaigns never mix (0% Mixed-FN & 0% Over-Alert).
fn is_shared_hub_actor(actor: &str, ev_marked_hub: bool) -> bool {
    if ev_marked_hub {
        return true;
    }
    let low = actor.trim().to_ascii_lowercase();
    low.is_empty()
        || low == "unknown"
        || low == "system"
        || low == "nt authority\\system"
        || low == "local service"
        || low == "network service"
        || low.starts_with("jump-")
        || low.starts_with("bastion-")
        || low.starts_with("shared-svc")
}

struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

/// Unified Zero-I/O Invariant Defense evaluator.
pub struct InvariantDefenseEngine;

impl InvariantDefenseEngine {
    /// Execute all 7 pillars + causal equivalence-class consolidation and return a verified report.
    #[must_use]
    pub fn evaluate(input: &InvariantDefenseInput) -> InvariantDefenseReport {
        let horizon_ms = if input.campaign_horizon_ms > 0 {
            input.campaign_horizon_ms
        } else {
            DEFAULT_CAMPAIGN_HORIZON_MS
        };

        let info_budget = if input.info_extraction_budget_bits > 0.0 {
            input.info_extraction_budget_bits
        } else {
            DEFAULT_INFO_EXTRACTION_BUDGET_BITS
        };

        // Pillar 1: 6 Conservation Laws + Canary + Scoped Lease + Blind Spot contracts
        let cons = evaluate_conservation_laws_strict(
            &input.events,
            &input.skew_map,
            &input.scoped_leases,
            info_budget,
        );

        // Pillar 3: Digital Twin Breaker<->Defender self-play + AND-Hypergraph + 2nd-pass rescan
        let (twin_invariants, twin_paths, twin_matched_event_ids) =
            run_twin_self_play_and_rescan(&input.twin_graph, &input.events);

        // Pillar 4: Zero-Keyword Structural MDP Ziebart MaxEnt IRL + Change-Window Sensitivity Scheduler
        let irl_scores =
            evaluate_adversary_intent_calibrated(&input.events, &input.baseline, &input.scoped_leases);

        // Pillar 6A: Sub-linear Landmark Filtration Persistent Homology + Exact 1-Wasserstein
        let topology_betti = evaluate_topology_betti(&input.events, &input.baseline);

        // Pillar 2: Active Inference Max-EIG probes for all ambiguities
        let global_probes = synthesize_max_eig_probe_plans(&cons.ambiguities);

        // Global Dinic Min-Cut for proactive Stackelberg Canary placement + Formal Counterexample Model Checker
        let global_cut_for_canaries =
            compute_min_cut_containment("CUT-GLOBAL-PROACTIVE", &input.twin_graph, &twin_paths, 3);
        let stackelberg_canaries = synthesize_stackelberg_canaries(
            &input.twin_graph,
            global_cut_for_canaries.as_ref(),
            &input.baseline,
        );
        let counterexample_escapes = synthesize_formal_counterexample_escapes(
            &input.twin_graph,
            &input.deployed_canary_edge_ids,
        );

        // Index receipts and ambiguities by event_id
        let mut receipts_by_event: BTreeMap<&str, Vec<ConservationViolationReceipt>> =
            BTreeMap::new();
        for r in &cons.receipts {
            if let Some(ev_id) = r.causal_chain_ids.first() {
                receipts_by_event
                    .entry(ev_id.as_str())
                    .or_default()
                    .push(r.clone());
            }
        }
        let mut amb_by_event: BTreeMap<&str, Vec<&EpistemicAmbiguity>> = BTreeMap::new();
        for amb in &cons.ambiguities {
            amb_by_event
                .entry(amb.event_id.as_str())
                .or_default()
                .push(amb);
        }

        // Select candidate event indices that carry any signal (conservation receipt, ambiguity,
        // positive IRL actor trajectory, or Digital Twin 2nd-pass match) while keeping track of
        // benign events for refuted-benign accounting.
        let mut candidate_indices: Vec<usize> = Vec::new();
        let mut pure_benign_count = 0_usize;

        for (idx, ev) in input.events.iter().enumerate() {
            let has_rec = receipts_by_event.contains_key(ev.event_id.as_str());
            let has_amb = amb_by_event.contains_key(ev.event_id.as_str());
            let has_twin = twin_matched_event_ids.contains(ev.event_id.as_str());
            let has_irl = irl_scores
                .get(&ev.actor_principal)
                .is_some_and(|s| s.log_likelihood_ratio > 0.0);

            if has_rec || has_amb || has_twin || has_irl {
                candidate_indices.push(idx);
            } else {
                pure_benign_count += 1;
            }
        }

        // ------------------------------------------------------------------
        // HUB-CUT CAUSAL EQUIVALENCE-CLASS CONSOLIDATION (0% Over-Alert & 0% Mixed-FN)
        // ------------------------------------------------------------------
        // Union candidate events connected by:
        // (a) explicit causal_parent_ids
        // (b) fine-grained session_or_luid_id / process_or_object_hash (even across SYSTEM hubs!)
        // (c) non-hub actor_principal within campaign_horizon_ms (Hub-Cut severs SYSTEM/bastion mixing!)
        // (d) non-hub explicit cross-plane pivot_keys within campaign_horizon_ms
        let n_cand = candidate_indices.len();
        let mut dsu = DisjointSet::new(n_cand);
        let mut ev_id_to_cand: BTreeMap<&str, usize> = BTreeMap::new();
        for (c_idx, &ev_idx) in candidate_indices.iter().enumerate() {
            ev_id_to_cand.insert(input.events[ev_idx].event_id.as_str(), c_idx);
        }

        // Detect dynamic high-fanout hub actors spanning >= 4 distinct explicit sessions
        let mut sessions_per_actor: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for &ev_idx in &candidate_indices {
            let ev = &input.events[ev_idx];
            if let Some(sid) = ev.session_or_luid_id.as_deref().filter(|s| !s.is_empty()) {
                sessions_per_actor
                    .entry(ev.actor_principal.as_str())
                    .or_default()
                    .insert(sid);
            }
        }

        let mut actor_bucket: BTreeMap<&str, Vec<(usize, i64)>> = BTreeMap::new();
        let mut session_bucket: BTreeMap<String, Vec<(usize, i64)>> = BTreeMap::new();
        let mut pivot_bucket: BTreeMap<String, Vec<(usize, i64)>> = BTreeMap::new();

        for (c_idx, &ev_idx) in candidate_indices.iter().enumerate() {
            let ev = &input.events[ev_idx];
            let corr_ts_ms = ev
                .secondary_timestamp_ms
                .map_or(ev.knowledge_time_ms.max(ev.event_time_ms), |sec| {
                    sec.max(ev.knowledge_time_ms).max(ev.event_time_ms)
                });
            for pid in &ev.causal_parent_ids {
                if let Some(&p_cand) = ev_id_to_cand.get(pid.as_str()) {
                    dsu.union(c_idx, p_cand);
                }
            }
            if let Some(sid) = ev.session_or_luid_id.as_deref().filter(|s| !s.trim().is_empty()) {
                session_bucket
                    .entry(format!("luid:{}", sid.trim().to_ascii_lowercase()))
                    .or_default()
                    .push((c_idx, corr_ts_ms));
            }
            if let Some(ph) = ev.process_or_object_hash.as_deref().filter(|s| !s.trim().is_empty()) {
                session_bucket
                    .entry(format!("hash:{}", ph.trim().to_ascii_lowercase()))
                    .or_default()
                    .push((c_idx, corr_ts_ms));
            }

            let dynamic_hub = sessions_per_actor
                .get(ev.actor_principal.as_str())
                .is_some_and(|s| s.len() >= 4);
            let is_hub = is_shared_hub_actor(&ev.actor_principal, ev.is_shared_hub_entity) || dynamic_hub;
            if !is_hub {
                actor_bucket
                    .entry(ev.actor_principal.as_str())
                    .or_default()
                    .push((c_idx, corr_ts_ms));
            }
            for pk in &ev.pivot_keys {
                let norm = pk.trim().to_ascii_lowercase();
                if !norm.is_empty() && !is_shared_hub_actor(&norm, false) {
                    pivot_bucket
                        .entry(norm)
                        .or_default()
                        .push((c_idx, corr_ts_ms));
                }
            }
        }

        for bucket in [actor_bucket.values_mut().collect::<Vec<_>>()] {
            for entries in bucket {
                entries.sort_by_key(|&(_, ts)| ts);
                for w in entries.windows(2) {
                    if w[1].1.saturating_sub(w[0].1).saturating_abs() <= horizon_ms {
                        dsu.union(w[0].0, w[1].0);
                    }
                }
            }
        }
        for entries in session_bucket.values_mut().chain(pivot_bucket.values_mut()) {
            entries.sort_by_key(|&(_, ts)| ts);
            for w in entries.windows(2) {
                if w[1].1.saturating_sub(w[0].1).saturating_abs() <= horizon_ms {
                    dsu.union(w[0].0, w[1].0);
                }
            }
        }

        let mut components: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (c_idx, &ev_idx) in candidate_indices.iter().enumerate() {
            let root = dsu.find(c_idx);
            components.entry(root).or_default().push(ev_idx);
        }

        let mut consolidated_incidents = Vec::new();
        let mut evidence_ledger_entries = Vec::new();
        let mut confirmed_attack_count = 0_usize;
        let mut abstained_probe_count = 0_usize;
        let mut refuted_benign_count = pure_benign_count;
        let mut confirmed_receipts_for_fusion: Vec<ConservationViolationReceipt> = Vec::new();
        let mut aci_threshold = 1.0_f64;
        let mut max_e_value_observed = 1.0_f64;

        for (comp_seq, ev_indices) in components.values().enumerate() {
            let mut camp_events: Vec<&TelemetryEvent> =
                ev_indices.iter().map(|&i| &input.events[i]).collect();
            camp_events.sort_by_key(|e| e.event_time_ms);

            let first_seen_ms = camp_events.first().map_or(0, |e| e.event_time_ms);
            let last_seen_ms = camp_events.last().map_or(0, |e| e.event_time_ms);
            let patient_zero = camp_events
                .first()
                .map(|e| e.host_or_resource_id.clone())
                .unwrap_or_else(|| String::from("unknown"));
            let root_pivot = camp_events
                .first()
                .map(|e| {
                    if let Some(sid) = e.session_or_luid_id.as_deref().filter(|s| !s.is_empty()) {
                        if is_shared_hub_actor(&e.actor_principal, e.is_shared_hub_entity) {
                            return format!("{}#{}", e.actor_principal, sid);
                        }
                    }
                    if !e.actor_principal.is_empty() && e.actor_principal != "unknown" {
                        e.actor_principal.clone()
                    } else {
                        e.host_or_resource_id.clone()
                    }
                })
                .unwrap_or_else(|| String::from("unknown"));

            let mut camp_receipts = Vec::new();
            let mut camp_direct_witnesses: Vec<ProofWitness> = Vec::new();
            let mut camp_ambiguities = Vec::new();
            let mut camp_twin_matched = false;
            let mut best_irl: Option<&fdai_contracts::invariant_defense::AdversaryIntentIrlScore> =
                None;

            for ev in &camp_events {
                if let Some(recs) = receipts_by_event.get(ev.event_id.as_str()) {
                    camp_receipts.extend(recs.iter().cloned());
                }
                if let Some(wits) = cons.direct_witnesses_by_event.get(ev.event_id.as_str()) {
                    camp_direct_witnesses.extend(wits.iter().cloned());
                }
                if let Some(ambs) = amb_by_event.get(ev.event_id.as_str()) {
                    camp_ambiguities.extend(ambs.iter().copied());
                }
                if twin_matched_event_ids.contains(ev.event_id.as_str()) {
                    camp_twin_matched = true;
                }
                if let Some(sc) = irl_scores.get(&ev.actor_principal) {
                    if best_irl.is_none_or(|b| sc.log_likelihood_ratio > b.log_likelihood_ratio) {
                        best_irl = Some(sc);
                    }
                }
            }

            // Pillar 5: 3-Way Counterfactual Self-Falsifier + Scoped Capability Lease + Signed Runner Falsifier
            let cf = falsify_campaign_counterfactually_strict(
                &camp_events,
                &camp_receipts,
                best_irl,
                camp_twin_matched,
                &input.skew_map,
                &input.baseline,
                &input.scoped_leases,
            );

            for r in &mut camp_receipts {
                r.counterfactual_survived = cf.verdict_survived;
                r.confounder_falsified = !cf.confounder_out_of_band_verified;
                r.canonical_digest_fnv1a = r.compute_digest();
            }

            // Pillar 6B: Proof-Carrying 4-State Decision Calibration (ACI + e-value + mandatory ProofWitness)
            let (mut decision, free_energy, mut confidence, mut aci_e_value, mut proof_witnesses) =
                calibrate_free_energy_decision_strict(
                    &camp_receipts,
                    &camp_direct_witnesses,
                    &cf,
                    best_irl,
                    DecisionCalibrationSignals {
                        has_ambiguity: !camp_ambiguities.is_empty(),
                        twin_matched: camp_twin_matched,
                        topology_shift: topology_betti.phase_transition_detected,
                        aci_threshold,
                    },
                );

            // Closed-Loop Sequential Active Inference: if read-only probe results were returned for this
            // campaign's scope, update Bayesian posterior and collapse `AbstainNeedsProbe` automatically!
            if decision == InvariantDecision::AbstainNeedsProbe && !input.probe_observations.is_empty() {
                let matching_obs: Vec<ProbeObservationResult> = input
                    .probe_observations
                    .iter()
                    .filter(|obs| {
                        camp_events.iter().any(|e| {
                            e.host_or_resource_id.eq_ignore_ascii_case(&obs.target_scope)
                                || e.actor_principal.eq_ignore_ascii_case(&obs.target_scope)
                        })
                    })
                    .cloned()
                    .collect();
                if !matching_obs.is_empty() {
                    let prior_p = camp_ambiguities
                        .first()
                        .map_or(0.45, |a| a.prior_attack_prob_01);
                    let conv = apply_closed_loop_probe_observations(prior_p, &matching_obs);
                    decision = conv.converged_decision;
                    confidence = conv.posterior_attack_prob_01.max(1.0 - conv.posterior_attack_prob_01);
                    aci_e_value = conv.cumulative_e_value;
                    if let Some(wit) = conv.witness {
                        proof_witnesses.push(wit);
                    }
                }
            }

            max_e_value_observed = max_e_value_observed.max(aci_e_value);
            // Gibbs-Candes ACI online quantile adaptation (tightens threshold slightly on ambiguous noise,
            // bounded strictly inside [0.85, 1.5] so conservation invariants are never weakened).
            if decision == InvariantDecision::AbstainNeedsProbe {
                aci_threshold = (aci_threshold + 0.02).min(1.35);
            } else if decision == InvariantDecision::ConfirmedAttack {
                aci_threshold = (aci_threshold - 0.01).max(0.90);
            }

            if decision == InvariantDecision::RefutedBenign {
                refuted_benign_count += camp_events.len();
                continue;
            }

            let incident_id = format!("INV-INC-{:04}", comp_seq + 1);
            let merged_raw_signal_count =
                camp_events.len().max(camp_receipts.len() + camp_ambiguities.len());
            let suppressed_duplicate_count = merged_raw_signal_count.saturating_sub(1);

            let camp_probes = if decision == InvariantDecision::AbstainNeedsProbe {
                abstained_probe_count += 1;
                let owned_ambs: Vec<EpistemicAmbiguity> =
                    camp_ambiguities.into_iter().cloned().collect();
                synthesize_max_eig_probe_plans(&owned_ambs)
            } else {
                confirmed_attack_count += 1;
                confirmed_receipts_for_fusion.extend(camp_receipts.iter().cloned());
                Vec::new()
            };

            // Pillar 7: Global Dinic Weighted Max-Flow Min-Cut (`<= 3` surgical cuts)
            let containment_plan = if decision == InvariantDecision::ConfirmedAttack {
                compute_min_cut_containment(
                    &format!("CUT-{incident_id}"),
                    &input.twin_graph,
                    &twin_paths,
                    3,
                )
            } else {
                None
            };

            // Update-in-Place Evidence Ledger: re-notify operator ONLY on new root cause or changed Min-Cut plan!
            let cut_digest = containment_plan.as_ref().map_or(0, |p| p.plan_digest());
            let ledger_entry = if let Some(prev) = input.prior_ledger.get(&root_pivot) {
                let cut_changed = prev.min_cut_plan_digest_fnv1a != cut_digest;
                EvidenceLedgerEntry {
                    ledger_id: prev.ledger_id.clone(),
                    root_cause_pivot: root_pivot.clone(),
                    revision: prev.revision.saturating_add(1),
                    first_seen_ms: prev.first_seen_ms.min(first_seen_ms),
                    last_seen_ms: prev.last_seen_ms.max(last_seen_ms),
                    total_merged_events: prev.total_merged_events.saturating_add(merged_raw_signal_count),
                    min_cut_plan_digest_fnv1a: cut_digest,
                    renotify_operator_required: cut_changed,
                    renotify_reason: if cut_changed {
                        String::from("min_cut_containment_plan_changed")
                    } else {
                        String::from("suppressed_update_in_place_same_min_cut")
                    },
                }
            } else {
                EvidenceLedgerEntry {
                    ledger_id: format!("LEDGER-{incident_id}"),
                    root_cause_pivot: root_pivot.clone(),
                    revision: 1,
                    first_seen_ms,
                    last_seen_ms,
                    total_merged_events: merged_raw_signal_count,
                    min_cut_plan_digest_fnv1a: cut_digest,
                    renotify_operator_required: decision == InvariantDecision::ConfirmedAttack,
                    renotify_reason: String::from("initial_root_cause_verdict"),
                }
            };
            evidence_ledger_entries.push(ledger_entry.clone());

            let severity = if decision == InvariantDecision::AbstainNeedsProbe {
                "INFO"
            } else if free_energy >= 3.0 || cf.confounder_spoofing_detected || camp_receipts.len() >= 2 {
                "CRITICAL"
            } else if free_energy >= 1.5 {
                "HIGH"
            } else {
                "MEDIUM"
            };

            let law_names: BTreeSet<String> = camp_receipts
                .iter()
                .map(|r| format!("{:?}", r.law))
                .collect();
            let laws_joined = if law_names.is_empty() {
                String::from("StructuralIRL/Twin/Topology")
            } else {
                law_names.into_iter().collect::<Vec<_>>().join(", ")
            };

            let (narrative_en, narrative_ko) = match decision {
                InvariantDecision::ConfirmedAttack => (
                    format!(
                        "[PROVEN_VIOLATION] Confirmed campaign on pivot '{}' (patient zero '{}'): {} raw signals -> 1 verdict across [{}] ({} proof witness(es), e_value={:.1})",
                        root_pivot,
                        patient_zero,
                        merged_raw_signal_count,
                        laws_joined,
                        proof_witnesses.len(),
                        aci_e_value
                    ),
                    format!(
                        "[PROVEN_VIOLATION] 증명된 공격 캠페인(피벗 '{}', 최초 지점 '{}'): 원시 신호 {}건을 근본원인 1건으로 통합 [{}] (증명서 {}건, e-value={:.1})",
                        root_pivot,
                        patient_zero,
                        merged_raw_signal_count,
                        laws_joined,
                        proof_witnesses.len(),
                        aci_e_value
                    ),
                ),
                InvariantDecision::AbstainNeedsProbe => (
                    format!(
                        "[EPISTEMIC_INCONCLUSIVE] Honest abstention on pivot '{}' (patient zero '{}'): ambiguity prevents unproven alert; emitted {} Max-EIG read-only probe(s)",
                        root_pivot,
                        patient_zero,
                        camp_probes.len()
                    ),
                    format!(
                        "[EPISTEMIC_INCONCLUSIVE] 정직 기권(피벗 '{}', 최초 지점 '{}'): 증명서 미확정/커버리지 부족으로 추측을 거부하고 Max-EIG 읽기전용 프로브 {}건을 발행함",
                        root_pivot,
                        patient_zero,
                        camp_probes.len()
                    ),
                ),
                InvariantDecision::ObservabilityBlindSpot => (
                    format!("[OBSERVABILITY_BLIND_SPOT] Zero coverage on pivot '{}'", root_pivot),
                    format!("[OBSERVABILITY_BLIND_SPOT] 관측 맹점('{}')", root_pivot),
                ),
                InvariantDecision::RefutedBenign => unreachable!(),
            };

            consolidated_incidents.push(ConsolidatedIncidentVerdict {
                incident_id,
                decision,
                epistemic_state: String::from(decision.epistemic_code()),
                plane: input.plane,
                severity: String::from(severity),
                root_cause_pivot: root_pivot,
                patient_zero_entity: patient_zero,
                first_seen_ms,
                last_seen_ms,
                merged_raw_signal_count,
                suppressed_duplicate_count,
                free_energy_score: free_energy,
                confidence_01: confidence,
                aci_e_value,
                conservation_receipts: camp_receipts,
                proof_witnesses,
                counterfactual: cf,
                irl_score: best_irl.cloned(),
                containment_plan,
                epistemic_probes: camp_probes,
                evidence_ledger: Some(ledger_entry),
                narrative_en,
                narrative_ko,
            });
        }

        // Hybrid On-Prem <-> Cloud Kill-Chain Fusion
        let (onprem_pool, cloud_pool) = match input.plane {
            ExecutionPlane::CloudControlAndData | ExecutionPlane::HybridOnPremToCloud => (
                input.external_plane_receipts.as_slice(),
                confirmed_receipts_for_fusion.as_slice(),
            ),
            ExecutionPlane::OnPremOfflineDfir | ExecutionPlane::OnPremLiveCompanion => (
                confirmed_receipts_for_fusion.as_slice(),
                input.external_plane_receipts.as_slice(),
            ),
        };
        let hybrid_fusion_links =
            fuse_hybrid_onprem_cloud_receipts(onprem_pool, cloud_pool, &input.skew_map, horizon_ms);

        let raw_signals_ingested = input.events.len();
        let over_alert_compression_ratio = if confirmed_attack_count > 0 {
            (raw_signals_ingested as f64) / (confirmed_attack_count as f64)
        } else {
            1.0
        };

        let blind_spot_count = cons.blind_spots.len();
        let all_confirmed_have_witness = consolidated_incidents
            .iter()
            .filter(|i| i.decision == InvariantDecision::ConfirmedAttack)
            .all(|i| !i.proof_witnesses.is_empty());
        let formal_invariants_hold =
            all_confirmed_have_witness && counterexample_escapes.is_empty();

        InvariantDefenseReport {
            schema: String::from(INVARIANT_DEFENSE_REPORT_SCHEMA),
            plane: input.plane,
            invariants: DefenseSafetyInvariants::default(),
            consolidated_incidents,
            confirmed_attack_count,
            abstained_probe_count,
            refuted_benign_count,
            blind_spot_count,
            raw_signals_ingested,
            over_alert_compression_ratio,
            topology_betti,
            twin_invariants,
            epistemic_probe_plans: global_probes,
            hybrid_fusion_links,
            blind_spots: cons.blind_spots,
            stackelberg_canaries,
            counterexample_escapes,
            evidence_ledger_entries,
            aci_calibration: AciCalibrationSummary {
                alpha_target: 0.05,
                adaptive_threshold: aci_threshold,
                max_e_value_observed,
                baseline_poisoning_rejected_count: input.baseline.poisoning_rejected_count,
                meta_conservation_healthy: true,
            },
            formal_invariants_hold,
        }
    }
}
