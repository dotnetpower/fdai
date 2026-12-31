// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Security Invariant DSL evaluation and Pearl Rung-2 Counterfactual Compromise Simulation.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::causal_ontology::{evaluate_unless_inhibition, CausalEdge, UnlessVerdict};
use fdai_contracts::subscription_security::{
    ActivitySignalKind, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionSecuritySnapshot,
};

use super::{
    compute_cumulative_intent_risk, CounterfactualBlastResult, InvariantViolationRecord,
    SecurityInvariantDsl,
};

fn is_attack_reachability_relation(rel: SecurityRelation) -> bool {
    !matches!(
        rel,
        SecurityRelation::UnrestrictedEgressToInternet
            | SecurityRelation::ModifiedBy
            | SecurityRelation::LacksDataplaneDiagnosticSink
    )
}

fn lacks_deletion_protection(n: &SecurityNode) -> bool {
    (n.is_crown_jewel && !n.resource_lock_can_not_delete)
        || (n.kind == SecurityNodeKind::KeyVault && !n.purge_protection_enabled)
        || (n.is_evidence_store && !n.worm_locked)
}

fn allows_local_auth(n: &SecurityNode) -> bool {
    n.local_auth_enabled
        && matches!(
            n.kind,
            SecurityNodeKind::KeyVault
                | SecurityNodeKind::Database
                | SecurityNodeKind::StorageAccount
                | SecurityNodeKind::ContainerRegistry
                | SecurityNodeKind::AiEndpoint
                | SecurityNodeKind::ContainerCluster
        )
}

fn with_several_identities(snapshot: &SubscriptionSecuritySnapshot) -> BTreeSet<&str> {
    let mut identities: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for edge in snapshot.edges.iter().filter(|edge| edge.relation == SecurityRelation::HasIdentity) {
        identities.entry(edge.from.as_str()).or_default().insert(edge.to.as_str());
    }
    identities.into_iter().filter(|(_, ids)| ids.len() >= 2).map(|(from, _)| from).collect()
}

/// The resource with the gap that `INV-02` or `INV-03` is about, the first one by its ID. The other
/// invariants are about acts and not about the state of a resource.
#[must_use]
pub fn resource_with_gap<'a>(snapshot: &'a SubscriptionSecuritySnapshot, invariant: &str) -> Option<&'a SecurityNode> {
    let first = |has_gap: &dyn Fn(&SecurityNode) -> bool| snapshot.nodes.iter().filter(|n| has_gap(n)).min_by(|a, b| a.node_id.cmp(&b.node_id));
    match invariant {
        "INV-02" => first(&lacks_deletion_protection),
        "INV-03" => first(&allows_local_auth).or_else(|| {
            let several = with_several_identities(snapshot);
            first(&|n| several.contains(n.node_id.as_str()))
        }),
        _ => None,
    }
}

pub fn evaluate_security_invariants(
    dsl: &SecurityInvariantDsl,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<InvariantViolationRecord> {
    let mut results = Vec::with_capacity(dsl.rules.len());

    // INV-01: Direct OR multi-hop untrusted exposure reaching crown jewels or RBAC mutation
    let exposed_crown = snapshot.nodes.iter().any(|n| {
        (n.is_crown_jewel || n.kind == SecurityNodeKind::KeyVault || n.kind == SecurityNodeKind::Database)
            && (n.is_internet_exposed || n.is_azure_cloud_exposed || n.public_network_access_enabled)
    });
    let mut adj_map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in &snapshot.edges {
        if is_attack_reachability_relation(e.relation) {
            adj_map.entry(e.from.as_str()).or_default().push(e.to.as_str());
        }
    }
    let crown_ids: BTreeSet<&str> = snapshot
        .nodes
        .iter()
        .filter(|n| {
            n.is_crown_jewel
                || n.is_evidence_store
                || matches!(
                    n.kind,
                    SecurityNodeKind::KeyVault
                        | SecurityNodeKind::Database
                        | SecurityNodeKind::SubscriptionControlPlane
                )
        })
        .map(|n| n.node_id.as_str())
        .collect();
    let mut multi_hop_exposed_crown = false;
    for entry in &snapshot.nodes {
        if !(entry.is_internet_exposed
            || entry.is_azure_cloud_exposed
            || entry.public_network_access_enabled
            || matches!(entry.kind, SecurityNodeKind::Internet | SecurityNodeKind::PublicEndpoint))
        {
            continue;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut q: VecDeque<(&str, usize)> = VecDeque::new();
        seen.insert(entry.node_id.as_str());
        q.push_back((entry.node_id.as_str(), 0));
        while let Some((cur, depth)) = q.pop_front() {
            if depth >= 6 {
                continue;
            }
            if let Some(nexts) = adj_map.get(cur) {
                for &nxt in nexts {
                    if crown_ids.contains(nxt) {
                        multi_hop_exposed_crown = true;
                        break;
                    }
                    if seen.insert(nxt) {
                        q.push_back((nxt, depth + 1));
                    }
                }
            }
            if multi_hop_exposed_crown {
                break;
            }
        }
        if multi_hop_exposed_crown {
            break;
        }
    }
    let unconstrained_rbac = snapshot
        .edges
        .iter()
        .any(|e| e.relation == SecurityRelation::CanMutateRbac);
    let inv01_violated = exposed_crown || multi_hop_exposed_crown || unconstrained_rbac;
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-01"),
        violated: inv01_violated,
        severity_score: if inv01_violated { 98 } else { 0 },
        evidence_summary: format!(
            "exposed_crown={exposed_crown}, multi_hop_exposed_crown={multi_hop_exposed_crown}, unconstrained_rbac={unconstrained_rbac}"
        ),
    });

    // INV-02: Anti-wiper & ransomware immutability
    let anti_wiper_gap = snapshot.nodes.iter().any(lacks_deletion_protection);
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-02"),
        violated: anti_wiper_gap,
        severity_score: if anti_wiper_gap { 96 } else { 0 },
        evidence_summary: format!("anti_wiper_or_worm_gap={anti_wiper_gap}"),
    });

    // INV-03: Identity sovereignty (no local auth on sensitive planes, no multi-MI co-location)
    let local_auth_gap = snapshot.nodes.iter().any(allows_local_auth);
    let multi_mi = !with_several_identities(snapshot).is_empty();
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-03"),
        violated: local_auth_gap || multi_mi,
        severity_score: if local_auth_gap || multi_mi { 88 } else { 0 },
        evidence_summary: format!("local_auth_gap={local_auth_gap}, multi_mi_colocation={multi_mi}"),
    });

    // INV-04: Telemetry & guardrail non-disappearance
    let guardrail_gap = snapshot.nodes.iter().any(|n| {
        n.daily_log_quota_capped
            || (n.kind == SecurityNodeKind::SubscriptionControlPlane
                && (!n.defender_enabled || !n.azure_policy_guardrail_enabled))
    }) || snapshot
        .activity_signals
        .iter()
        .any(|s| matches!(s.kind, ActivitySignalKind::LogQuotaExhausted | ActivitySignalKind::PolicyAssignmentDeleted | ActivitySignalKind::ResourceLockDeleted));
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-04"),
        violated: guardrail_gap,
        severity_score: if guardrail_gap { 94 } else { 0 },
        evidence_summary: format!("guardrail_or_telemetry_gap={guardrail_gap}"),
    });

    // INV-05: Connected-system & supply-chain boundary
    let supply_chain_gap = snapshot
        .edges
        .iter()
        .any(|e| e.relation == SecurityRelation::UnrestrictedEgressToInternet)
        || snapshot
            .nodes
            .iter()
            .any(|n| n.kind == SecurityNodeKind::RunnerHost && !n.trusted_launch_enabled)
        || snapshot
            .activity_signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::UnsignedImageDeployed);
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-05"),
        violated: supply_chain_gap,
        severity_score: if supply_chain_gap { 86 } else { 0 },
        evidence_summary: format!("supply_chain_or_egress_gap={supply_chain_gap}"),
    });

    // INV-06: Per-actor cumulative intent risk across signals (split-task / multi-signal abuse)
    let mut per_actor_signal_risk: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for s in &snapshot.activity_signals {
        let scaled = s.anomaly_score_x100 / 4;
        let pts = u16::try_from(scaled.clamp(15, 250)).unwrap_or(250);
        per_actor_signal_risk
            .entry(s.actor_id.trim().to_ascii_lowercase())
            .or_default()
            .push(pts);
    }
    let max_actor_cumulative = per_actor_signal_risk
        .values()
        .map(|risks| compute_cumulative_intent_risk(risks, 0))
        .max()
        .unwrap_or(0);
    let inv06_violated = max_actor_cumulative >= dsl.cumulative_intent_risk_threshold;
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-06"),
        violated: inv06_violated,
        severity_score: if inv06_violated {
            max_actor_cumulative.min(100)
        } else {
            0
        },
        evidence_summary: format!(
            "max_actor_cumulative_risk={max_actor_cumulative}, threshold={}",
            dsl.cumulative_intent_risk_threshold
        ),
    });

    results.extend(super::evaluate_cost_and_stealth_invariants(dsl, snapshot));
    results.extend(super::evaluate_agentic_killchain_invariants(dsl, snapshot));

    results
}

/// Pearl Rung 2 Counterfactual Compromise Simulator (`do(compromise(X)=1)` × 3-valued `unless` inhibitors).
/// Predicts unknown zero-day blast radius BEFORE any exploit occurs (`PLAN-002`, `PLAN-003`, `PLAN-006`).
#[must_use]
pub fn simulate_counterfactual_compromise(
    snapshot: &SubscriptionSecuritySnapshot,
    active_inhibitors: &BTreeMap<String, Option<bool>>,
) -> Vec<CounterfactualBlastResult> {
    let nodes_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();
    let mut adj: BTreeMap<&str, Vec<(&str, CausalEdge)>> = BTreeMap::new();
    for edge in &snapshot.edges {
        let mut inhibitors = Vec::new();
        match edge.relation {
            SecurityRelation::ExposesToInternet | SecurityRelation::ExposesToAzureCloud => {
                inhibitors.push(String::from("edge_waf_and_private_link"));
            }
            SecurityRelation::CanMutateRbac | SecurityRelation::CanDisableGuardrail => {
                inhibitors.push(String::from("azure_policy_deny_and_abac"));
            }
            SecurityRelation::HasIdentity | SecurityRelation::CanReadSecret => {
                inhibitors.push(String::from("single_mi_and_private_kv"));
            }
            SecurityRelation::UnrestrictedEgressToInternet => {
                inhibitors.push(String::from("azure_firewall_fqdn_udr"));
            }
            _ => {}
        }
        adj.entry(edge.from.as_str()).or_default().push((
            edge.to.as_str(),
            CausalEdge {
                from: edge.from.clone(),
                to: edge.to.clone(),
                weight: 1.0,
                unless_inhibitors: inhibitors,
            },
        ));
    }

    // Red-team hardened (`RT-SEC-09`): dynamically normalize EVERY inhibitor declared on graph edges
    // so any unmeasured inhibitor evaluates as `UnlessVerdict::Unknown` (never silently `Allow`).
    let mut normalized_inhibitors = active_inhibitors.clone();
    for edge_vec in adj.values() {
        for (_, cedge) in edge_vec {
            for inh in &cedge.unless_inhibitors {
                normalized_inhibitors.entry(inh.clone()).or_insert(None);
            }
        }
    }

    let mut results = Vec::new();
    for start in &snapshot.nodes {
        // Hypothetically compromise every workload, runner, endpoint, human principal, or internet node
        if !matches!(
            start.kind,
            SecurityNodeKind::Internet
                | SecurityNodeKind::PublicEndpoint
                | SecurityNodeKind::ComputeWorkload
                | SecurityNodeKind::ContainerCluster
                | SecurityNodeKind::RunnerHost
                | SecurityNodeKind::HumanPrincipal
        ) {
            continue;
        }

        let mut visited: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<(&str, usize, Option<&str>)> = VecDeque::new();
        visited.insert(start.node_id.as_str());
        queue.push_back((start.node_id.as_str(), 0, None));

        let mut crown_jewels = BTreeSet::new();
        let mut uncertain_edges = 0_usize;
        let mut inhibited_edges = 0_usize;
        let mut first_hop_counts: BTreeMap<&str, usize> = BTreeMap::new();

        while let Some((curr, depth, first_hop)) = queue.pop_front() {
            if depth >= 6 {
                continue;
            }
            let Some(outs) = adj.get(curr) else {
                continue;
            };
            for (next, cedge) in outs {
                match evaluate_unless_inhibition(cedge, &normalized_inhibitors) {
                    UnlessVerdict::Inhibit => {
                        inhibited_edges += 1;
                        continue;
                    }
                    UnlessVerdict::Unknown => {
                        // Epistemic safety: unknown inhibitor cannot guarantee protection!
                        uncertain_edges += 1;
                    }
                    UnlessVerdict::Allow => {}
                }
                let hop_anchor = first_hop.unwrap_or(*next);
                if let Some(n) = nodes_by_id.get(*next) {
                    if n.is_crown_jewel
                        || n.is_evidence_store
                        || matches!(
                            n.kind,
                            SecurityNodeKind::KeyVault
                                | SecurityNodeKind::Database
                                | SecurityNodeKind::SubscriptionControlPlane
                        )
                    {
                        crown_jewels.insert(n.node_id.clone());
                        *first_hop_counts.entry(hop_anchor).or_insert(0) += 1;
                    }
                }
                if visited.insert(*next) {
                    queue.push_back((*next, depth + 1, Some(hop_anchor)));
                }
            }
        }

        if !crown_jewels.is_empty() {
            let top_choke = first_hop_counts
                .into_iter()
                .max_by_key(|(_, cnt)| *cnt)
                .map_or_else(|| start.node_id.clone(), |(id, _)| String::from(id));
            let score = u16::try_from(
                (crown_jewels.len().saturating_mul(25) + uncertain_edges.saturating_mul(10)).min(100),
            )
            .unwrap_or(100);
            results.push(CounterfactualBlastResult {
                compromised_node_id: start.node_id.clone(),
                reachable_crown_jewels: crown_jewels.into_iter().collect(),
                uncertain_inhibitor_edges: uncertain_edges,
                inhibited_edges,
                blast_radius_score: score,
                top_choke_point: top_choke,
            });
        }
    }

    results.sort_by(|a, b| {
        b.blast_radius_score
            .cmp(&a.blast_radius_score)
            .then_with(|| a.compromised_node_id.cmp(&b.compromised_node_id))
    });
    results
}

