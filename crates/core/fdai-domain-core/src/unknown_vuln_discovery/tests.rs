// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_contracts::subscription_security::{
    ActivitySignalKind, SecurityActivitySignal, SecurityEdge, SecurityNode, SecurityNodeKind,
    SecurityRelation, SubscriptionSecuritySnapshot,
};

#[test]
fn invariant_dsl_passes_on_hardened_and_flags_violations_on_exposed_snapshot() {
    let dsl = SecurityInvariantDsl::default();
    let mut clean = SubscriptionSecuritySnapshot::new("sub-clean", 1_750_000_000_000);
    let mut sub_cp = SecurityNode::hardened_default(
        "sub-cp",
        SecurityNodeKind::SubscriptionControlPlane,
        "Microsoft.Subscription/controlPlane",
        "subscription",
        "sub-clean",
    );
    sub_cp.is_crown_jewel = true;
    clean.nodes.push(sub_cp);
    let clean_res = evaluate_security_invariants(&dsl, &clean);
    assert!(clean_res.iter().all(|r| !r.violated));

    let mut dirty = clean.clone();
    let mut kv = SecurityNode::hardened_default(
        "kv-1",
        SecurityNodeKind::KeyVault,
        "Microsoft.KeyVault/vaults",
        "rg-app",
        "kv-app",
    );
    kv.is_crown_jewel = true;
    kv.public_network_access_enabled = true;
    kv.purge_protection_enabled = false;
    kv.local_auth_enabled = true;
    dirty.nodes.push(kv);
    dirty.activity_signals.push(SecurityActivitySignal {
        signal_id: String::from("s1"),
        event_time_ms: 1_750_000_000_000,
        actor_id: String::from("sp-1"),
        target_node_id: String::from("kv-1"),
        kind: ActivitySignalKind::LogQuotaExhausted,
        anomaly_score_x100: 1200,
        detail: String::from("quota exhausted"),
    });

    let dirty_res = evaluate_security_invariants(&dsl, &dirty);
    assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-01" && r.violated));
    assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-02" && r.violated));
    assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-03" && r.violated));
    assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-04" && r.violated));
    assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-06" && r.violated));
}

#[test]
fn counterfactual_compromise_respects_three_valued_unless_inhibitors() {
    let mut snap = SubscriptionSecuritySnapshot::new("sub-cf", 1_750_000_000_000);
    let mut internet = SecurityNode::hardened_default(
        "internet",
        SecurityNodeKind::Internet,
        "external.internet",
        "external",
        "Internet",
    );
    internet.is_internet_exposed = true;
    let vm = SecurityNode::hardened_default(
        "vm-web",
        SecurityNodeKind::ComputeWorkload,
        "Microsoft.Compute/virtualMachines",
        "rg-web",
        "vm-web",
    );
    let mut kv = SecurityNode::hardened_default(
        "kv-prod",
        SecurityNodeKind::KeyVault,
        "Microsoft.KeyVault/vaults",
        "rg-core",
        "kv-prod",
    );
    kv.is_crown_jewel = true;
    snap.nodes = vec![internet, vm, kv];
    snap.edges = vec![
        SecurityEdge {
            from: String::from("internet"),
            to: String::from("vm-web"),
            relation: SecurityRelation::ExposesToInternet,
            detail: String::from("public web"),
            port: Some(443),
            privilege_level: String::from("public"),
        },
        SecurityEdge {
            from: String::from("vm-web"),
            to: String::from("kv-prod"),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("KV access"),
            port: Some(443),
            privilege_level: String::from("reader"),
        },
    ];

    // Unknown inhibitors -> epistemic safety escalates blast radius!
    let unknown_map: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let unguarded = simulate_counterfactual_compromise(&snap, &unknown_map);
    assert!(!unguarded.is_empty());
    assert!(unguarded[0].uncertain_inhibitor_edges >= 1);

    // Verified active inhibitors -> blocks counterfactual path!
    let mut guarded_map: BTreeMap<String, Option<bool>> = BTreeMap::new();
    guarded_map.insert(String::from("edge_waf_and_private_link"), Some(true));
    guarded_map.insert(String::from("single_mi_and_private_kv"), Some(true));
    let guarded = simulate_counterfactual_compromise(&snap, &guarded_map);
    assert!(guarded.is_empty());
}

#[test]
fn detects_silent_disappearance_novelty_and_multilayer_weak_signals() {
    let silent = detect_silent_disappearance(
        &[SensorHeartbeatObservation {
            sensor_id: String::from("defender-aks"),
            sensor_kind: String::from("DefenderForContainers"),
            last_seen_ms: 1_000,
            max_silence_ms: 60_000,
            expected_active: true,
        }],
        200_000,
    );
    assert_eq!(silent.len(), 1);
    assert_eq!(silent[0].severity, AttackPathSeverity::Critical);

    let mut base = BTreeSet::new();
    base.insert(ActivityFiveTuple {
        actor_id: String::from("alice"),
        action: String::from("read"),
        resource_group: String::from("rg-app"),
        asn: String::from("AS1000"),
        user_agent: String::from("azcli"),
    });
    let replay = ActivityFiveTuple {
        actor_id: String::from("alice"),
        action: String::from("read"),
        resource_group: String::from("rg-app"),
        asn: String::from("AS99999"),
        user_agent: String::from("python-requests"),
    };
    let nov = evaluate_first_seen_novelty(&replay, &base);
    assert!(nov.is_first_seen);
    assert_eq!(nov.novelty_risk_score, 80);

    let chains = correlate_multilayer_weak_signals(
        &[
            WeakSignalEvent {
                layer: String::from("entra"),
                actor_id: String::from("alice"),
                target_id: String::from("mfa"),
                event_time_ms: 100_000,
                risk_points: 70,
                description: String::from("MFA reset"),
            },
            WeakSignalEvent {
                layer: String::from("keyvault"),
                actor_id: String::from("alice"),
                target_id: String::from("kv-1"),
                event_time_ms: 120_000,
                risk_points: 90,
                description: String::from("secret list burst"),
            },
        ],
        60_000,
        200,
    );
    assert_eq!(chains.len(), 1);
    assert!(chains[0].escalated);
}

#[test]
fn redteam_evasion_tests_sliding_window_future_clock_and_multihop_inv01() {
    // RT-SEC-06: Trailing benign noise event must NOT evict earlier attack burst, and mixed-case actor merges
    let chains = correlate_multilayer_weak_signals(
        &[
            WeakSignalEvent {
                layer: String::from("entra"),
                actor_id: String::from("Alice@Example.Invalid"),
                target_id: String::from("mfa"),
                event_time_ms: 100_000,
                risk_points: 90,
                description: String::from("MFA reset"),
            },
            WeakSignalEvent {
                layer: String::from("keyvault"),
                actor_id: String::from("alice@example.invalid"),
                target_id: String::from("kv-1"),
                event_time_ms: 110_000,
                risk_points: 90,
                description: String::from("KV burst"),
            },
            WeakSignalEvent {
                layer: String::from("read"),
                actor_id: String::from("alice@example.invalid"),
                target_id: String::from("rg"),
                event_time_ms: 900_000,
                risk_points: 1,
                description: String::from("decoy trailing event"),
            },
        ],
        60_000,
        200,
    );
    assert_eq!(chains.len(), 1);

    // RT-SEC-07: Forged future timestamp & non-positive max_silence_ms must alert
    let forged = detect_silent_disappearance(
        &[
            SensorHeartbeatObservation {
                sensor_id: String::from("s-future"),
                sensor_kind: String::from("Defender"),
                last_seen_ms: 500_000,
                max_silence_ms: 60_000,
                expected_active: true,
            },
            SensorHeartbeatObservation {
                sensor_id: String::from("s-zero"),
                sensor_kind: String::from("Defender"),
                last_seen_ms: 100_000,
                max_silence_ms: 0,
                expected_active: true,
            },
        ],
        100_000,
    );
    assert_eq!(forged.len(), 2);

    // RT-SEC-08: Multi-hop exposure to private Key Vault caught by INV-01
    let mut snap = SubscriptionSecuritySnapshot::new("sub-mh", 1_750_000_000_000);
    let mut internet = SecurityNode::hardened_default(
        "internet",
        SecurityNodeKind::Internet,
        "external.internet",
        "external",
        "Internet",
    );
    internet.is_internet_exposed = true;
    let vm = SecurityNode::hardened_default(
        "vm-1",
        SecurityNodeKind::ComputeWorkload,
        "Microsoft.Compute/virtualMachines",
        "rg",
        "vm-1",
    );
    let mut kv = SecurityNode::hardened_default(
        "kv-priv",
        SecurityNodeKind::KeyVault,
        "Microsoft.KeyVault/vaults",
        "rg",
        "kv-priv",
    );
    kv.is_crown_jewel = true;
    snap.nodes = vec![internet, vm, kv];
    snap.edges = vec![
        SecurityEdge {
            from: String::from("internet"),
            to: String::from("vm-1"),
            relation: SecurityRelation::ExposesToInternet,
            detail: String::from("web"),
            port: Some(443),
            privilege_level: String::from("public"),
        },
        SecurityEdge {
            from: String::from("vm-1"),
            to: String::from("kv-priv"),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("MI"),
            port: Some(443),
            privilege_level: String::from("reader"),
        },
    ];
    let invs = evaluate_security_invariants(&SecurityInvariantDsl::default(), &snap);
    assert!(invs.iter().any(|r| r.invariant_id == "INV-01" && r.violated));
}
