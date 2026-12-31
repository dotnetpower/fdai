// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The one thing that an invariant about settings (`INV-01` to `INV-05`) is told for, with its severity.
//!
//! A setting alone is as grave as the rule that checks the same setting: `AP-01` for an open network, `AP-02`
//! for a missing lock, and so on. It is critical only when someone can already get in, or acted.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityActivitySignal, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionSecuritySnapshot,
};

use crate::azure_resource_hot_causal_shield::is_trusted_azure_backup_actor;
use super::invariants_and_blast::{allows_local_auth, is_attack_reachability_relation, with_several_identities};

const HIGH: u16 = 88;
const ADVICE: u16 = 60;

/// `gap` is a key of `alert_words`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostureGap {
    pub gap: &'static str,
    pub target: String,
    pub resource_group: String,
    /// Empty when nobody acted.
    pub actor: String,
    pub score: u16,
    /// How many other resources have a gap of this invariant too.
    pub others: usize,
}

fn is_same_resource(target: &str, node: &SecurityNode) -> bool {
    let (target, id) = (target.trim().to_ascii_lowercase(), node.node_id.trim().to_ascii_lowercase());
    // Every resource lies below the subscription, so only an act on the subscription itself counts there.
    target == id || (node.kind != SecurityNodeKind::SubscriptionControlPlane && target.strip_prefix(&id).is_some_and(|rest| rest.starts_with('/')))
}

/// Whether someone acted on this resource, or prepares to destroy data anywhere in the subscription.
#[must_use]
pub fn is_under_attack(snapshot: &SubscriptionSecuritySnapshot, node: &SecurityNode) -> bool {
    snapshot.activity_signals.iter().any(|signal| match signal.kind {
        ActivitySignalKind::BackupOrRecoveryNeutralized => !is_trusted_azure_backup_actor(&signal.actor_id),
        ActivitySignalKind::ResourceLockDeleted
        | ActivitySignalKind::PolicyAssignmentDeleted
        | ActivitySignalKind::CloudCmkOrCryptoTampered
        | ActivitySignalKind::MassDataWriteOrEncryptBurst => true,
        _ => is_same_resource(&signal.target_node_id, node),
    })
}

/// How grave missing deletion protection is, for `AP-02` and `INV-02` alike.
#[must_use]
pub fn deletion_gap_severity(snapshot: &SubscriptionSecuritySnapshot, node: &SecurityNode, only_unlocked: bool) -> AttackPathSeverity {
    if is_under_attack(snapshot, node) {
        AttackPathSeverity::Critical
    } else if only_unlocked {
        AttackPathSeverity::Medium
    } else {
        AttackPathSeverity::High
    }
}

struct Found<'a> {
    snapshot: &'a SubscriptionSecuritySnapshot,
    all: Vec<PostureGap>,
}

impl Found<'_> {
    fn add(&mut self, gap: &'static str, target: &str, actor: &str, score: u16) {
        let resource_group = self.snapshot.nodes.iter().find(|n| n.node_id.eq_ignore_ascii_case(target)).map(|n| n.resource_group.clone());
        self.all.push(PostureGap {
            gap, target: String::from(target), resource_group: resource_group.unwrap_or_default(), actor: String::from(actor), score, others: 0,
        });
    }

    fn node(&mut self, gap: &'static str, node: &SecurityNode, score: u16, attacked: u16) {
        self.add(gap, &node.node_id, "", if is_under_attack(self.snapshot, node) { attacked } else { score });
    }

    fn acts(&mut self, score: u16, gap_of: impl Fn(&SecurityActivitySignal) -> Option<&'static str>) {
        for signal in &self.snapshot.activity_signals {
            if let Some(gap) = gap_of(signal) {
                self.add(gap, &signal.target_node_id, &signal.actor_id, score);
            }
        }
    }

    /// The gravest one, and among equals the first by its ID, so that the same state names the same resource.
    fn worst(self) -> Option<PostureGap> {
        let targets: BTreeSet<&str> = self.all.iter().map(|gap| gap.target.as_str()).collect();
        let others = targets.len().saturating_sub(1);
        self.all.into_iter().min_by(|a, b| (b.score, &a.target).cmp(&(a.score, &b.target))).map(|gap| PostureGap { others, ..gap })
    }
}

fn is_exposed(node: &SecurityNode) -> bool {
    node.is_internet_exposed || node.is_azure_cloud_exposed
}

fn is_crown(node: &SecurityNode) -> bool {
    node.is_crown_jewel
        || node.is_evidence_store
        || matches!(node.kind, SecurityNodeKind::KeyVault | SecurityNodeKind::Database | SecurityNodeKind::SubscriptionControlPlane)
}

/// Important resources that can be reached from an open one within six steps.
fn reachable_crowns(snapshot: &SubscriptionSecuritySnapshot) -> Vec<(&SecurityNode, bool)> {
    let crowns: BTreeMap<&str, &SecurityNode> = snapshot.nodes.iter().filter(|n| is_crown(n)).map(|n| (n.node_id.as_str(), n)).collect();
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in snapshot.edges.iter().filter(|edge| is_attack_reachability_relation(edge.relation)) {
        next.entry(edge.from.as_str()).or_default().push(edge.to.as_str());
    }
    let mut out = Vec::new();
    // Every entry shares the visited set: what was reached once needs no second look. The internet comes last,
    // because its direct step to an open network is no path through another resource.
    let is_internet = |n: &SecurityNode| n.kind == SecurityNodeKind::Internet;
    for internet in [false, true] {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<(&str, usize)> = snapshot
            .nodes
            .iter()
            .filter(|n| if internet { is_internet(n) } else { !is_internet(n) && (is_exposed(n) || n.public_network_access_enabled || n.kind == SecurityNodeKind::PublicEndpoint) })
            .map(|n| (n.node_id.as_str(), 0))
            .collect();
        while let Some((at, depth)) = queue.pop_front() {
            if depth >= 6 {
                continue;
            }
            for &to in next.get(at).into_iter().flatten() {
                if let Some(crown) = crowns.get(to) {
                    let only_open_network = internet && depth == 0 && crown.public_network_access_enabled && !is_exposed(crown);
                    out.push((*crown, only_open_network));
                } else if seen.insert(to) {
                    queue.push_back((to, depth + 1));
                }
            }
        }
    }
    out
}

/// What an invariant about settings is told for. `None` when everything is in order, and for the invariants
/// that are about acts.
#[must_use]
pub fn posture_gap(snapshot: &SubscriptionSecuritySnapshot, invariant: &str) -> Option<PostureGap> {
    let mut found = Found { snapshot, all: Vec::new() };
    match invariant {
        "INV-01" => {
            for node in snapshot.nodes.iter().filter(|n| n.is_crown_jewel || matches!(n.kind, SecurityNodeKind::KeyVault | SecurityNodeKind::Database)) {
                if is_exposed(node) {
                    found.node("open_to_internet", node, 98, 98);
                } else if node.public_network_access_enabled {
                    found.node("open_network", node, HIGH, 98);
                }
            }
            for (node, only_open_network) in reachable_crowns(snapshot) {
                if only_open_network {
                    found.node("open_network", node, HIGH, 98);
                } else {
                    found.node("reachable", node, 98, 98);
                }
            }
            let escalation = snapshot.activity_signals.iter().find(|s| s.kind == ActivitySignalKind::RbacEscalation);
            for edge in snapshot.edges.iter().filter(|e| e.relation == SecurityRelation::CanMutateRbac) {
                match escalation {
                    Some(act) => found.add("rights_raised", &act.target_node_id, &act.actor_id, 98),
                    None => found.add("standing_admin", &edge.to, "", HIGH),
                }
            }
        }
        "INV-02" => {
            for node in &snapshot.nodes {
                if node.kind == SecurityNodeKind::KeyVault && !node.purge_protection_enabled {
                    found.node("purge_off", node, HIGH, 96);
                }
                if node.is_evidence_store && !node.worm_locked {
                    found.node("records_changeable", node, HIGH, 96);
                }
                if node.is_crown_jewel && !node.resource_lock_can_not_delete {
                    found.node("no_lock", node, ADVICE, 96);
                }
            }
        }
        "INV-03" => {
            let several = with_several_identities(snapshot);
            for node in &snapshot.nodes {
                if allows_local_auth(node) {
                    found.node("keys_allowed", node, HIGH, HIGH);
                } else if several.contains(node.node_id.as_str()) {
                    found.node("several_identities", node, HIGH - 1, HIGH - 1);
                }
            }
        }
        "INV-04" => {
            found.acts(94, |signal| match signal.kind {
                ActivitySignalKind::LogQuotaExhausted => Some("log_limit_reached"),
                ActivitySignalKind::PolicyAssignmentDeleted => Some("policy_deleted"),
                ActivitySignalKind::ResourceLockDeleted => Some("lock_deleted"),
                _ => None,
            });
            for node in &snapshot.nodes {
                if node.kind == SecurityNodeKind::SubscriptionControlPlane && !node.defender_enabled {
                    found.node("defender_off", node, HIGH, 94);
                } else if node.kind == SecurityNodeKind::SubscriptionControlPlane && !node.azure_policy_guardrail_enabled {
                    found.node("policy_off", node, HIGH, 94);
                }
                if node.daily_log_quota_capped {
                    found.node("log_limit", node, HIGH, 94);
                }
            }
        }
        "INV-05" => {
            found.acts(86, |signal| (signal.kind == ActivitySignalKind::UnsignedImageDeployed).then_some("unsigned_image"));
            for edge in snapshot.edges.iter().filter(|e| e.relation == SecurityRelation::UnrestrictedEgressToInternet) {
                found.add("open_outbound", &edge.from, "", 86);
            }
            for node in snapshot.nodes.iter().filter(|n| n.kind == SecurityNodeKind::RunnerHost && !n.trusted_launch_enabled) {
                found.add("runner_unprotected", &node.node_id, "", 86);
            }
        }
        _ => {}
    }
    found.worst()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::SecurityEdge;

    fn node(id: &str, kind: SecurityNodeKind, change: impl Fn(&mut SecurityNode)) -> SecurityNode {
        let mut node = SecurityNode::hardened_default(id, kind, "t", "rg", id);
        change(&mut node);
        node
    }

    fn act(kind: ActivitySignalKind, target: &str) -> SecurityActivitySignal {
        SecurityActivitySignal {
            signal_id: String::from("s"), event_time_ms: 1, actor_id: String::from("ann"), target_node_id: String::from(target), kind,
            anomaly_score_x100: 300, detail: String::new(),
        }
    }

    fn told(invariant: &str, nodes: &[SecurityNode], acts: &[SecurityActivitySignal]) -> Option<(&'static str, String, u16)> {
        let mut snapshot = SubscriptionSecuritySnapshot::new("sub", 1);
        snapshot.nodes = nodes.to_vec();
        snapshot.activity_signals = acts.to_vec();
        posture_gap(&snapshot, invariant).map(|gap| (gap.gap, gap.target, gap.score))
    }

    #[test]
    fn a_missing_protection_is_critical_only_with_an_attack() {
        let vault = node("/s/kv", SecurityNodeKind::KeyVault, |n| n.purge_protection_enabled = false);
        let disk = node("/s/a-disk", SecurityNodeKind::ManagedDisk, |n| {
            n.is_crown_jewel = true;
            n.resource_lock_can_not_delete = false;
        });
        let gaps = [disk.clone(), vault];
        let of = |gap, target: &str, score| Some((gap, String::from(target), score));
        assert_eq!(told("INV-02", &gaps, &[]), of("purge_off", "/s/kv", 88), "the worst gap is told, not the first resource");
        assert_eq!(told("INV-02", std::slice::from_ref(&disk), &[]), of("no_lock", "/s/a-disk", 60));
        let denied = |target: &str| act(ActivitySignalKind::DeniedProbeAttempt, target);
        assert_eq!(told("INV-02", &gaps, &[denied("/s/other")]), of("purge_off", "/s/kv", 88), "an act elsewhere");
        assert_eq!(told("INV-02", &gaps, &[denied("/S/KV/secrets/x")]), of("purge_off", "/s/kv", 96), "an act on the vault");
        assert_eq!(told("INV-02", &gaps, &[denied("/s/a-disk")]), of("no_lock", "/s/a-disk", 96));
        let wiped = act(ActivitySignalKind::BackupOrRecoveryNeutralized, "/s/vault-2");
        assert_eq!(told("INV-02", &gaps, &[wiped]).map(|gap| gap.2), Some(96), "someone removes the backups");
        assert_eq!(told("INV-02", &[], &[denied("/s/kv")]), None);
    }

    #[test]
    fn a_guardrail_that_is_off_is_high_and_one_that_was_removed_is_critical() {
        let subscription = node("/subscriptions/s", SecurityNodeKind::SubscriptionControlPlane, |n| n.defender_enabled = false);
        let score = |acts: &[SecurityActivitySignal]| told("INV-04", std::slice::from_ref(&subscription), acts).map(|gap| (gap.0, gap.2));
        assert_eq!(score(&[]), Some(("defender_off", 88)));
        assert_eq!(score(&[act(ActivitySignalKind::DeniedProbeAttempt, "/subscriptions/s/x")]), Some(("defender_off", 88)));
        let deleted = act(ActivitySignalKind::PolicyAssignmentDeleted, "/subscriptions/s/p");
        assert_eq!(score(&[deleted]).map(|gap| gap.1), Some(94));
    }

    #[test]
    fn an_open_network_is_high_and_a_way_in_is_critical() {
        let open = node("db", SecurityNodeKind::Database, |n| n.public_network_access_enabled = true);
        let exposed = node("db", SecurityNodeKind::Database, |n| n.is_internet_exposed = true);
        let gap = |nodes: &[SecurityNode], edges: &[(&str, &str, SecurityRelation)], acts: &[SecurityActivitySignal]| {
            let mut snapshot = SubscriptionSecuritySnapshot::new("sub", 1);
            snapshot.nodes = nodes.to_vec();
            snapshot.nodes.push(node("external:internet", SecurityNodeKind::Internet, |_| {}));
            snapshot.edges = edges
                .iter()
                .map(|(from, to, relation)| SecurityEdge {
                    from: String::from(*from), to: String::from(*to), relation: *relation, detail: String::new(), port: None, privilege_level: String::new(),
                })
                .collect();
            snapshot.activity_signals = acts.to_vec();
            posture_gap(&snapshot, "INV-01").map(|gap| (gap.gap, gap.target, gap.score))
        };
        let of = |gap, target: &str, score| Some((gap, String::from(target), score));
        let network = ("external:internet", "db", SecurityRelation::ExposesToInternet);
        assert_eq!(gap(std::slice::from_ref(&open), &[network], &[]), of("open_network", "db", 88));
        assert_eq!(gap(&[open], &[network], &[act(ActivitySignalKind::DeniedProbeAttempt, "db")]), of("open_network", "db", 98));
        assert_eq!(gap(&[exposed], &[], &[]), of("open_to_internet", "db", 98));
        let vm = node("vm", SecurityNodeKind::ComputeWorkload, |n| n.is_internet_exposed = true);
        let vault = node("kv", SecurityNodeKind::KeyVault, |_| {});
        let steps = [("vm", "mi", SecurityRelation::HasIdentity), ("mi", "kv", SecurityRelation::CanReadSecret)];
        assert_eq!(gap(&[vm, vault.clone()], &steps, &[]), of("reachable", "kv", 98));
        let owner = [("person", "/subscriptions/s", SecurityRelation::CanMutateRbac)];
        assert_eq!(gap(std::slice::from_ref(&vault), &owner, &[]), of("standing_admin", "/subscriptions/s", 88));
        assert_eq!(gap(&[vault], &owner, &[act(ActivitySignalKind::RbacEscalation, "role")]), of("rights_raised", "role", 98));
    }
}
