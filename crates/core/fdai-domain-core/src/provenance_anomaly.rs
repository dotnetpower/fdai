// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-I/O GPU-Free Runtime Provenance Graph Anomaly & Root-Cause Attribution Engine
//! (`provenance_anomaly.rs`, grounded in Velox USENIX Sec'25, KAIROS IEEE S&P'24, R-CAID IEEE S&P'24).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    TruncatedBudgetReceipt, VulnerabilityDomain,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProvenanceEdgeKind {
    ProcessExec,
    FileReadSensitive,
    FileWriteExecutable,
    NetworkOutbound,
    CredentialAccess,
    PrivilegeChange,
}

impl ProvenanceEdgeKind {
    #[must_use]
    pub const fn base_risk_weight(self) -> f64 {
        match self {
            Self::ProcessExec => 0.15,
            Self::FileReadSensitive => 0.30,
            Self::FileWriteExecutable => 0.35,
            Self::NetworkOutbound => 0.25,
            Self::CredentialAccess => 0.45,
            Self::PrivilegeChange => 0.50,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenanceEvent {
    pub event_id: String,
    pub timestamp_ms: i64,
    pub subject_node: String,
    pub object_node: String,
    pub edge_kind: ProvenanceEdgeKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProvenanceAnomalyReport {
    pub anomaly_detected: bool,
    pub structural_anomaly_score: f64,
    pub root_cause_subject: String,
    pub summary_attack_edges: Vec<String>,
    pub budget_receipt: TruncatedBudgetReceipt,
    pub proof_contracts: Vec<ProofCarryingFindingContract>,
}

#[must_use]
pub fn evaluate_provenance_window(
    events: &[ProvenanceEvent],
    baseline_signatures: &BTreeSet<(String, ProvenanceEdgeKind, String)>,
    max_window_events: usize,
    anomaly_threshold: f64,
) -> ProvenanceAnomalyReport {
    let budget = TraversalBudget::new(8, max_window_events, 64);
    let mut ordered: Vec<&ProvenanceEvent> = events.iter().collect();
    ordered.sort_by(|a, b| {
        a.timestamp_ms
            .cmp(&b.timestamp_ms)
            .then_with(|| a.event_id.cmp(&b.event_id))
    });
    let evicted = ordered.len().saturating_sub(max_window_events);
    let active_events: &[&ProvenanceEvent] = if max_window_events == 0 {
        &[]
    } else if evicted > 0 {
        &ordered[evicted..]
    } else {
        &ordered[..]
    };
    let receipt = evaluate_traversal_budget(
        budget,
        1,
        active_events.len(),
        active_events.len().min(budget.max_paths),
        evicted,
    );

    let mut reverse_parents: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut unseen_weight_sum = 0.0_f64;
    let mut distinct_unseen_kinds: BTreeSet<ProvenanceEdgeKind> = BTreeSet::new();
    let mut summary_edges = Vec::new();
    let mut anomalous_subjects: BTreeMap<&str, f64> = BTreeMap::new();

    for ev in active_events {
        if ev.subject_node != ev.object_node {
            reverse_parents
                .entry(ev.object_node.as_str())
                .or_default()
                .insert(ev.subject_node.as_str());
        }
        let sig = (
            ev.subject_node.clone(),
            ev.edge_kind,
            ev.object_node.clone(),
        );
        if !baseline_signatures.contains(&sig) {
            let w = ev.edge_kind.base_risk_weight();
            unseen_weight_sum += w;
            distinct_unseen_kinds.insert(ev.edge_kind);
            *anomalous_subjects.entry(ev.subject_node.as_str()).or_insert(0.0) += w;
            if summary_edges.len() < 32 {
                summary_edges.push(format!(
                    "{}--{:?}-->{}",
                    ev.subject_node, ev.edge_kind, ev.object_node
                ));
            }
        }
    }

    let diversity_bonus = if distinct_unseen_kinds.len() >= 3 {
        0.25
    } else {
        0.0
    };
    let raw_score = (unseen_weight_sum * 0.65 + diversity_bonus).clamp(0.0, 1.0);
    let threshold = if anomaly_threshold.is_finite() {
        anomaly_threshold.clamp(0.05, 0.99)
    } else {
        0.65
    };
    let anomaly_detected = raw_score >= threshold && !summary_edges.is_empty();

    let mut root_mass: BTreeMap<&str, f64> = BTreeMap::new();
    for (&subj, &weight) in &anomalous_subjects {
        let mut queue = std::collections::VecDeque::new();
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        queue.push_back((subj, 0_usize));
        visited.insert(subj);
        let mut found_roots = Vec::new();
        while let Some((curr, depth)) = queue.pop_front() {
            let unvisited_parents: Vec<&str> = reverse_parents
                .get(curr)
                .map(|ps| ps.iter().copied().filter(|p| !visited.contains(p)).collect())
                .unwrap_or_default();
            if depth >= 8 || unvisited_parents.is_empty() {
                found_roots.push(curr);
                continue;
            }
            for p in unvisited_parents {
                visited.insert(p);
                queue.push_back((p, depth.saturating_add(1)));
            }
        }
        let share = weight / (found_roots.len().max(1) as f64);
        for r in found_roots {
            *root_mass.entry(r).or_insert(0.0) += share;
        }
    }
    let root_cause = root_mass
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| a.0.cmp(b.0)))
        .map_or("", |(s, _)| *s);

    let mut proof_contracts = Vec::new();
    if anomaly_detected {
        proof_contracts.push(ProofCarryingFindingContract::new_shadow_verified(
            format!("PROV-ANOM-{root_cause}"),
            VulnerabilityDomain::ProvenanceAnomaly,
            "CWE-693",
            if root_cause.is_empty() {
                "unknown-root"
            } else {
                root_cause
            },
            "Velox+KAIROS+R-CAID",
            &summary_edges.join(";"),
            None,
            ProofEvidenceGrade::RuntimeProvenanceAttributed,
            raw_score,
            receipt,
        ));
    }

    ProvenanceAnomalyReport {
        anomaly_detected,
        structural_anomaly_score: raw_score,
        root_cause_subject: root_cause.to_owned(),
        summary_attack_edges: summary_edges,
        budget_receipt: receipt,
        proof_contracts,
    }
}

/// KAIROS-style rolling temporal drift detector + `unknown_vuln_discovery` weak-signal bridge.
#[must_use]
pub fn evaluate_rolling_provenance_drift(
    prior_window: &[ProvenanceEvent],
    current_window: &[ProvenanceEvent],
    max_window_events: usize,
    drift_threshold: f64,
) -> (ProvenanceAnomalyReport, f64, bool) {
    let prior_sigs: BTreeSet<(String, ProvenanceEdgeKind, String)> = prior_window
        .iter()
        .map(|e| (e.subject_node.clone(), e.edge_kind, e.object_node.clone()))
        .collect();
    let report = evaluate_provenance_window(
        current_window,
        &prior_sigs,
        max_window_events,
        if drift_threshold.is_finite() {
            drift_threshold
        } else {
            0.55
        },
    );
    let weak_events: Vec<crate::unknown_vuln_discovery::WeakSignalEvent> = current_window
        .iter()
        .filter(|e| {
            !prior_sigs.contains(&(e.subject_node.clone(), e.edge_kind, e.object_node.clone()))
        })
        .map(|e| crate::unknown_vuln_discovery::WeakSignalEvent {
            layer: match e.edge_kind {
                ProvenanceEdgeKind::PrivilegeChange | ProvenanceEdgeKind::CredentialAccess => {
                    String::from("entra")
                }
                ProvenanceEdgeKind::NetworkOutbound => String::from("network"),
                _ => String::from("workload"),
            },
            actor_id: if report.root_cause_subject.is_empty() {
                e.subject_node.clone()
            } else {
                report.root_cause_subject.clone()
            },
            target_id: e.object_node.clone(),
            event_time_ms: e.timestamp_ms,
            risk_points: (e.edge_kind.base_risk_weight() * 200.0).round() as u16,
            description: format!("{}--{:?}-->{}", e.subject_node, e.edge_kind, e.object_node),
        })
        .collect();
    let weak_verdicts =
        crate::unknown_vuln_discovery::correlate_multilayer_weak_signals(&weak_events, 60_000, 150);
    let weak_escalated = weak_verdicts.iter().any(|v| v.escalated);
    let drift_score = report.structural_anomaly_score;
    (report, drift_score, weak_escalated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velox_kairos_rcaid_detects_multistage_zero_day_and_traces_root_cause_without_benign_fp() {
        let baseline = BTreeSet::from([(
            String::from("nginx"),
            ProvenanceEdgeKind::NetworkOutbound,
            String::from("app-upstream:8080"),
        )]);
        let benign_events = vec![ProvenanceEvent {
            event_id: String::from("e0"),
            timestamp_ms: 1000,
            subject_node: String::from("nginx"),
            object_node: String::from("app-upstream:8080"),
            edge_kind: ProvenanceEdgeKind::NetworkOutbound,
        }];
        let clean = evaluate_provenance_window(&benign_events, &baseline, 128, 0.65);
        assert!(!clean.anomaly_detected);
        assert!(clean.proof_contracts.is_empty());

        let attack_events = vec![
            ProvenanceEvent {
                event_id: String::from("e1"),
                timestamp_ms: 2000,
                subject_node: String::from("nginx"),
                object_node: String::from("sh-child"),
                edge_kind: ProvenanceEdgeKind::ProcessExec,
            },
            ProvenanceEvent {
                event_id: String::from("e2"),
                timestamp_ms: 2100,
                subject_node: String::from("sh-child"),
                object_node: String::from("/var/run/secrets/token"),
                edge_kind: ProvenanceEdgeKind::CredentialAccess,
            },
            ProvenanceEvent {
                event_id: String::from("e3"),
                timestamp_ms: 2200,
                subject_node: String::from("sh-child"),
                object_node: String::from("cluster-admin"),
                edge_kind: ProvenanceEdgeKind::PrivilegeChange,
            },
            ProvenanceEvent {
                event_id: String::from("e4"),
                timestamp_ms: 2300,
                subject_node: String::from("sh-child"),
                object_node: String::from("198.51.100.9:443"),
                edge_kind: ProvenanceEdgeKind::NetworkOutbound,
            },
        ];
        let detected = evaluate_provenance_window(&attack_events, &baseline, 128, 0.65);
        assert!(detected.anomaly_detected);
        assert_eq!(detected.root_cause_subject, "nginx");
        assert_eq!(detected.proof_contracts.len(), 1);
        assert!(detected.proof_contracts[0].invariants_hold());
        assert!(detected.budget_receipt.is_complete());

        let truncated = evaluate_provenance_window(&attack_events, &baseline, 2, 0.50);
        assert!(truncated.budget_receipt.truncated);
        assert_eq!(truncated.budget_receipt.omitted_count, 2);

        // Out-of-order stream must retain the newest events rather than evicting them,
        // and zero window limit must fail closed as truncated.
        let mut reversed = attack_events;
        reversed.reverse();
        let kept_newest = evaluate_provenance_window(&reversed, &baseline, 3, 0.50);
        assert!(kept_newest.anomaly_detected);
        assert!(kept_newest.budget_receipt.truncated);
        let zero_win = evaluate_provenance_window(&reversed, &baseline, 0, 0.50);
        assert!(zero_win.budget_receipt.truncated);
        assert!(!zero_win.anomaly_detected);
    }

    #[test]
    fn rcaid_fanout_dag_and_kairos_rolling_drift_attribute_common_root_and_escalate_weak_signals() {
        let prior = vec![ProvenanceEvent {
            event_id: String::from("p1"),
            timestamp_ms: 1000,
            subject_node: String::from("api-gw"),
            object_node: String::from("healthz"),
            edge_kind: ProvenanceEdgeKind::NetworkOutbound,
        }];
        let current = vec![
            ProvenanceEvent {
                event_id: String::from("c1"),
                timestamp_ms: 5000,
                subject_node: String::from("api-gw"),
                object_node: String::from("worker-a"),
                edge_kind: ProvenanceEdgeKind::ProcessExec,
            },
            ProvenanceEvent {
                event_id: String::from("c2"),
                timestamp_ms: 5100,
                subject_node: String::from("api-gw"),
                object_node: String::from("worker-b"),
                edge_kind: ProvenanceEdgeKind::ProcessExec,
            },
            ProvenanceEvent {
                event_id: String::from("c3"),
                timestamp_ms: 5200,
                subject_node: String::from("worker-a"),
                object_node: String::from("/etc/shadow"),
                edge_kind: ProvenanceEdgeKind::CredentialAccess,
            },
            ProvenanceEvent {
                event_id: String::from("c4"),
                timestamp_ms: 5300,
                subject_node: String::from("worker-b"),
                object_node: String::from("root-role"),
                edge_kind: ProvenanceEdgeKind::PrivilegeChange,
            },
            ProvenanceEvent {
                event_id: String::from("c5"),
                timestamp_ms: 5400,
                subject_node: String::from("worker-b"),
                object_node: String::from("203.0.113.7:443"),
                edge_kind: ProvenanceEdgeKind::NetworkOutbound,
            },
        ];
        let (report, drift_score, weak_escalated) =
            evaluate_rolling_provenance_drift(&prior, &current, 64, 0.55);
        assert!(report.anomaly_detected);
        assert!(drift_score >= 0.55);
        assert_eq!(report.root_cause_subject, "api-gw");
        assert!(weak_escalated);
        assert!(report.proof_contracts[0].invariants_hold());
    }
}
