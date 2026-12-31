// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_contracts::subscription_security::{
    ActiveChangeWindow, ActivitySignalKind, SecurityActivitySignal,
};

fn sample_hardened_subscription() -> SubscriptionSecuritySnapshot {
    let mut snap = SubscriptionSecuritySnapshot::new("sub-demo-hardened", 1_750_000_000_000);
    let mut sub_cp = SecurityNode::hardened_default(
        "sub-cp",
        SecurityNodeKind::SubscriptionControlPlane,
        "Microsoft.Subscription/controlPlane",
        "subscription",
        "sub-demo-hardened",
    );
    sub_cp.is_crown_jewel = true;

    let mut kv = SecurityNode::hardened_default(
        "kv-prod",
        SecurityNodeKind::KeyVault,
        "Microsoft.KeyVault/vaults",
        "rg-app-prod",
        "kv-app-prod",
    );
    kv.is_crown_jewel = true;

    let mut pg = SecurityNode::hardened_default(
        "pg-prod",
        SecurityNodeKind::Database,
        "Microsoft.DBforPostgreSQL/flexibleServers",
        "rg-app-prod",
        "pg-app-prod",
    );
    pg.is_crown_jewel = true;

    let mut st_ev = SecurityNode::hardened_default(
        "st-evidence",
        SecurityNodeKind::StorageAccount,
        "Microsoft.Storage/storageAccounts",
        "rg-app-prod",
        "stevidenceprod",
    );
    st_ev.is_evidence_store = true;
    st_ev.is_crown_jewel = true;

    let app = SecurityNode::hardened_default(
        "aks-api",
        SecurityNodeKind::ContainerCluster,
        "Microsoft.ContainerService/managedClusters",
        "rg-app-prod",
        "aks-app-prod",
    );

    let mi = SecurityNode::hardened_default(
        "mi-api",
        SecurityNodeKind::ManagedIdentity,
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "rg-app-prod",
        "id-api-ro",
    );

    snap.nodes = vec![sub_cp, kv, pg, st_ev, app, mi];
    snap.edges = vec![
        SecurityEdge {
            from: String::from("aks-api"),
            to: String::from("mi-api"),
            relation: SecurityRelation::HasIdentity,
            detail: String::from("single OIDC workload identity"),
            port: None,
            privilege_level: String::from("reader"),
        },
        SecurityEdge {
            from: String::from("mi-api"),
            to: String::from("kv-prod"),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("private endpoint KV Secrets User"),
            port: Some(443),
            privilege_level: String::from("secrets_user"),
        },
    ];
    snap
}

#[test]
fn hardened_subscription_has_zero_false_positives_and_ironclad_grade() {
    let snap = sample_hardened_subscription();
    let res = evaluate_subscription_defense(&snap);
    assert!(!res.stale_evidence_abstained);
    assert!(res.attack_paths.is_empty());
    assert!(res.notifications.is_empty());
    assert_eq!(res.defense_score_100, 100);
    assert_eq!(res.posture_grade, "IRONCLAD");
}

#[test]
fn stale_or_empty_snapshot_abstains_instead_of_claiming_safe() {
    let empty = SubscriptionSecuritySnapshot::new("sub-empty", 1_750_000_000_000);
    let res_empty = evaluate_subscription_defense(&empty);
    assert!(res_empty.stale_evidence_abstained);
    assert_eq!(res_empty.posture_grade, "ABSTAINED");

    let mut stale = sample_hardened_subscription();
    stale.freshness_seconds = stale.max_freshness_seconds + 1;
    let res_stale = evaluate_subscription_defense(&stale);
    assert!(res_stale.stale_evidence_abstained);
    assert_eq!(res_stale.posture_grade, "ABSTAINED");
}

#[test]
fn detects_multi_hop_exposure_to_crown_jewel_and_ranks_choke_point() {
    let mut snap = sample_hardened_subscription();
    let mut internet = SecurityNode::hardened_default(
        "internet",
        SecurityNodeKind::Internet,
        "external.internet",
        "external",
        "Internet",
    );
    internet.is_internet_exposed = true;

    let mut exposed_vm = SecurityNode::hardened_default(
        "vm-web-01",
        SecurityNodeKind::ComputeWorkload,
        "Microsoft.Compute/virtualMachines",
        "rg-customer-web",
        "vm-customer-web-01",
    );
    exposed_vm.is_azure_cloud_exposed = true;

    let mi_priv = SecurityNode::hardened_default(
        "mi-overbroad",
        SecurityNodeKind::ManagedIdentity,
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "rg-customer-web",
        "id-web-overbroad",
    );

    snap.nodes.extend([internet, exposed_vm, mi_priv]);
    snap.edges.extend([
        SecurityEdge {
            from: String::from("internet"),
            to: String::from("vm-web-01"),
            relation: SecurityRelation::ExposesToAzureCloud,
            detail: String::from("NSG Allow AzureCloud -> TCP 80"),
            port: Some(80),
            privilege_level: String::from("unauthenticated"),
        },
        SecurityEdge {
            from: String::from("vm-web-01"),
            to: String::from("mi-overbroad"),
            relation: SecurityRelation::HasIdentity,
            detail: String::from("attached UAMI"),
            port: None,
            privilege_level: String::from("contributor"),
        },
        SecurityEdge {
            from: String::from("mi-overbroad"),
            to: String::from("kv-prod"),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("KV Secrets Officer"),
            port: Some(443),
            privilege_level: String::from("officer"),
        },
        SecurityEdge {
            from: String::from("mi-overbroad"),
            to: String::from("pg-prod"),
            relation: SecurityRelation::CanWriteData,
            detail: String::from("DB admin access"),
            port: Some(5432),
            privilege_level: String::from("admin"),
        },
        SecurityEdge {
            from: String::from("mi-overbroad"),
            to: String::from("sub-cp"),
            relation: SecurityRelation::CanMutateRbac,
            detail: String::from("User Access Administrator"),
            port: None,
            privilege_level: String::from("uaa"),
        },
    ]);

    let res = evaluate_subscription_defense(&snap);
    assert!(res.attack_paths.iter().any(|f| f.signature_id == "AP-01"));
    assert!(res.attack_paths.iter().any(|f| f.signature_id == "AP-03"));
    assert!(
        res.choke_points
            .iter()
            .any(|c| c.node_id == "vm-web-01" && c.paths_severed >= 2)
    );
    assert!(res.notifications.iter().all(|n| {
        n.requires_hil_approval
            && n.autonomy_mode == SHADOW_AUTONOMY_MODE
            && n.route_name == ROUTE_ATTACK_PATH_ALERT
            && n.should_deliver_now
    }));
}

#[test]
fn a_missing_protection_is_named_without_a_claim_about_the_other() {
    let summaries = |purge: bool, lock: bool| {
        let mut snap = sample_hardened_subscription();
        for node in snap.nodes.iter_mut().filter(|n| n.node_id == "kv-prod") {
            node.purge_protection_enabled = purge;
            node.resource_lock_can_not_delete = lock;
        }
        let found = evaluate_subscription_defense(&snap).attack_paths;
        let gap = found.into_iter().find(|f| f.signature_id == "AP-02");
        if let Some(gap) = &gap {
            let expected = if purge { AttackPathSeverity::Medium } else { AttackPathSeverity::High };
            assert_eq!(gap.severity, expected, "a missing lock alone is advice, and no setting alone is an emergency");
        }
        gap.map(|f| (f.summary_en, f.summary_ko)).unwrap_or_default()
    };
    let (en, ko) = summaries(false, true);
    assert!(en.contains("purge protection is off") && !en.contains("lock"), "{en}");
    assert!(ko.contains("영구 삭제 방지 꺼짐") && !ko.contains("잠금"), "{ko}");
    let (en, ko) = summaries(true, false);
    assert!(en.contains("no CanNotDelete lock") && !en.contains("purge protection"), "{en}");
    assert!(ko.contains("삭제 잠금 없음") && !ko.contains("꺼짐"), "{ko}");
    assert_eq!(summaries(true, true), Default::default());
}

#[test]
fn detects_structural_ironclad_gaps_across_subscription_resources() {
    let mut snap = sample_hardened_subscription();
    for node in &mut snap.nodes {
        match node.node_id.as_str() {
            "sub-cp" => {
                node.defender_enabled = false;
                node.azure_policy_guardrail_enabled = false;
            }
            "kv-prod" => {
                node.purge_protection_enabled = false;
                node.resource_lock_can_not_delete = false;
            }
            "pg-prod" => {
                node.local_auth_enabled = true;
            }
            "st-evidence" => {
                node.worm_locked = false;
                node.daily_log_quota_capped = true;
            }
            _ => {}
        }
    }
    let mut runner = SecurityNode::hardened_default(
        "vm-runner",
        SecurityNodeKind::RunnerHost,
        "Microsoft.Compute/virtualMachines",
        "rg-ops",
        "vm-deploy-runner",
    );
    runner.trusted_launch_enabled = false;
    let mi_extra = SecurityNode::hardened_default(
        "mi-extra",
        SecurityNodeKind::ManagedIdentity,
        "Microsoft.ManagedIdentity/userAssignedIdentities",
        "rg-ops",
        "id-extra",
    );
    let internet = SecurityNode::hardened_default(
        "ext-net",
        SecurityNodeKind::Internet,
        "external.internet",
        "external",
        "Internet",
    );
    snap.nodes.extend([runner, mi_extra, internet]);
    snap.edges.extend([
        SecurityEdge {
            from: String::from("vm-runner"),
            to: String::from("mi-api"),
            relation: SecurityRelation::HasIdentity,
            detail: String::from("primary MI"),
            port: None,
            privilege_level: String::from("exec"),
        },
        SecurityEdge {
            from: String::from("vm-runner"),
            to: String::from("mi-extra"),
            relation: SecurityRelation::HasIdentity,
            detail: String::from("secondary MI"),
            port: None,
            privilege_level: String::from("exec"),
        },
        SecurityEdge {
            from: String::from("vm-runner"),
            to: String::from("ext-net"),
            relation: SecurityRelation::UnrestrictedEgressToInternet,
            detail: String::from("default outbound allowed"),
            port: Some(443),
            privilege_level: String::from("egress"),
        },
        SecurityEdge {
            from: String::from("mi-extra"),
            to: String::from("sub-cp"),
            relation: SecurityRelation::CanDisableGuardrail,
            detail: String::from("broad write without policy"),
            port: None,
            privilege_level: String::from("write"),
        },
    ]);

    let res = evaluate_subscription_defense(&snap);
    let sigs: BTreeSet<&str> = res
        .attack_paths
        .iter()
        .map(|f| f.signature_id.as_str())
        .collect();
    for expected in [
        "AP-02", "AP-04", "AP-05", "AP-06", "AP-07", "AP-08", "AP-09", "AP-10", "AP-11",
    ] {
        assert!(sigs.contains(expected), "missing expected signature {expected}");
    }
    assert_eq!(res.posture_grade, "CRITICAL_EXPOSURE");
}

#[test]
fn a_switched_off_rule_finds_nothing_and_sends_nothing() {
    let mut snap = sample_hardened_subscription();
    if let Some(pg) = snap.nodes.iter_mut().find(|n| n.node_id == "pg-prod") {
        pg.local_auth_enabled = true;
    }
    let before = evaluate_subscription_defense(&snap);
    let off = before.attack_paths.first().expect("a finding").signature_id.clone();
    snap.switched_off_signatures.insert(off.clone());
    let after = evaluate_subscription_defense(&snap);
    assert!(after.attack_paths.iter().all(|f| f.signature_id != off));
    assert!(after.notifications.iter().all(|n| !n.title_en.contains(&off)));
    assert!(after.attack_paths.len() < before.attack_paths.len());
}

#[test]
fn active_attack_chain_and_canary_tripwire_never_suppressed_by_cooldown_or_change_window() {
    let mut snap = sample_hardened_subscription();
    let now = snap.observed_at_ms;
    snap.active_change_window = Some(ActiveChangeWindow {
        window_id: String::from("chg-001"),
        scoped_resource_groups: vec![String::from("rg-app-prod")],
        starts_at_ms: now - 60_000,
        ends_at_ms: now + 60_000,
    });
    // Add a non-active structural finding on pg-prod -> should be held by change window
    if let Some(pg) = snap.nodes.iter_mut().find(|n| n.node_id == "pg-prod") {
        pg.local_auth_enabled = true;
    }
    // Add correlated active attack chain + canary honeytoken touch + prompt injection
    snap.activity_signals = vec![
        SecurityActivitySignal {
            signal_id: String::from("sig-1"),
            event_time_ms: now - 30_000,
            actor_id: String::from("sp-suspect"),
            target_node_id: String::from("kv-prod"),
            kind: ActivitySignalKind::PublicAccessEnabled,
            anomaly_score_x100: 420,
            detail: String::from("publicNetworkAccess toggled to Enabled"),
        },
        SecurityActivitySignal {
            signal_id: String::from("sig-2"),
            event_time_ms: now - 10_000,
            actor_id: String::from("sp-suspect"),
            target_node_id: String::from("kv-prod"),
            kind: ActivitySignalKind::KeyVaultMassSecretRead,
            anomaly_score_x100: 510,
            detail: String::from("42 secrets read in 8 seconds"),
        },
        SecurityActivitySignal {
            signal_id: String::from("sig-3"),
            event_time_ms: now - 5_000,
            actor_id: String::from("sp-suspect"),
            target_node_id: String::from("kv-prod"),
            kind: ActivitySignalKind::CanaryHoneytokenTouched,
            anomaly_score_x100: 999,
            detail: String::from("canary-decoy-key accessed"),
        },
        SecurityActivitySignal {
            signal_id: String::from("sig-4"),
            event_time_ms: now - 2_000,
            actor_id: String::from("ext-user"),
            target_node_id: String::from("aks-api"),
            kind: ActivitySignalKind::SuspiciousPromptInjectionAttempt,
            anomaly_score_x100: 380,
            detail: String::from("indirect prompt injection attempting bypass approval"),
        },
    ];

    let res = evaluate_subscription_defense(&snap);
    assert_eq!(res.posture_grade, "ACTIVE_THREAT");

    // Posture-only AP-07 in rg-app-prod is held by active change window
    let ap07_alert = res
        .notifications
        .iter()
        .find(|n| n.title_en.contains("[AP-07]"));
    assert!(ap07_alert.is_some_and(|a| a.held_by_change_window && !a.should_deliver_now));

    // Canary AP-13 & Active chain AP-12 & Prompt Injection AP-14 deliver immediately!
    for must_deliver in ["[AP-13]", "[AP-12]", "[AP-14]"] {
        let found = res
            .notifications
            .iter()
            .find(|n| n.title_en.contains(must_deliver));
        assert!(
            found.is_some_and(|a| a.should_deliver_now && !a.held_by_change_window),
            "expected active alert {must_deliver} to bypass change window and deliver now"
        );
    }
}

#[test]
fn cooldown_and_reviewed_exemption_suppress_repeat_posture_noise_with_audit_flags() {
    let mut snap = sample_hardened_subscription();
    if let Some(pg) = snap.nodes.iter_mut().find(|n| n.node_id == "pg-prod") {
        pg.local_auth_enabled = true;
    }
    let first = evaluate_subscription_defense(&snap);
    let first_alert = first.notifications.first();
    assert!(first_alert.is_some_and(|a| a.should_deliver_now));

    // Simulate repeat scan within cooldown window
    if let Some(alert) = first_alert {
        snap.recent_alert_timestamps_ms
            .insert(alert.dedup_key.clone(), snap.observed_at_ms - 60_000);
    }
    let second = evaluate_subscription_defense(&snap);
    assert!(second
        .notifications
        .first()
        .is_some_and(|a| a.suppressed_by_cooldown && !a.should_deliver_now));

    // Clear cooldown and test reviewed exemption
    snap.recent_alert_timestamps_ms.clear();
    snap.exemptions.push(SecurityExemption {
        exemption_id: String::from("exm-pg-001"),
        signature_id: String::from("AP-07"),
        target_node_id: String::from("pg-prod"),
        expires_at_ms: snap.observed_at_ms + 86_400_000,
        approved_by: String::from("security-approver@example.invalid"),
        rationale: String::from("temporary migration window"),
    });
    let third = evaluate_subscription_defense(&snap);
    assert!(third
        .notifications
        .first()
        .is_some_and(|a| a.suppressed_by_exemption && !a.should_deliver_now));
}

#[test]
fn assessment_json_roundtrip_and_shadow_hil_contract_preserved() -> Result<(), String> {
    let mut snap = sample_hardened_subscription();
    if let Some(kv) = snap.nodes.iter_mut().find(|n| n.node_id == "kv-prod") {
        kv.public_network_access_enabled = true;
        kv.purge_protection_enabled = false;
    }
    let assessment = evaluate_subscription_defense(&snap);
    let serialized = serde_json::to_string(&assessment).map_err(|e| e.to_string())?;
    let parsed: SubscriptionDefenseAssessment =
        serde_json::from_str(&serialized).map_err(|e| e.to_string())?;
    assert_eq!(parsed, assessment);
    assert!(parsed.attack_paths.iter().all(|f| {
        f.requires_hil_approval && f.autonomy_mode == SHADOW_AUTONOMY_MODE
    }));
    Ok(())
}

#[test]
fn shadow_ai_ap15_detects_malicious_and_runaway_agent_patterns_and_honors_change_window_confounder() {
    let mut snap = sample_hardened_subscription();
    let mut aoai = SecurityNode::hardened_default(
        "aoai-shadow-1",
        SecurityNodeKind::AiEndpoint,
        "Microsoft.CognitiveServices/accounts",
        "rg-ai-prod",
        "aoai-shadow-1",
    );
    aoai.public_network_access_enabled = true;
    aoai.local_auth_enabled = true;
    snap.nodes.push(aoai);

    // 1. Malicious Shadow-AI: unapproved AOAI + 3 LLM deployments + Z=5.20 token spike -> Critical AP-15 immediate alert!
    let t0 = snap.observed_at_ms - 120_000;
    for (idx, model) in ["gpt-a", "gpt-b", "gpt-c"].iter().enumerate() {
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: format!("sig-aoai-dep-{idx}"),
            event_time_ms: t0 + (idx as i64) * 15_000,
            actor_id: String::from("spn-rogue-agent"),
            target_node_id: String::from("aoai-shadow-1"),
            kind: ActivitySignalKind::UnauthorizedModelDeploymentBurst,
            anomaly_score_x100: 440,
            detail: format!("deployed model {model}"),
        });
    }
    snap.activity_signals.push(SecurityActivitySignal {
        signal_id: String::from("sig-aoai-spike-1"),
        event_time_ms: t0 + 60_000,
        actor_id: String::from("spn-rogue-agent"),
        target_node_id: String::from("aoai-shadow-1"),
        kind: ActivitySignalKind::AiEndpointUsageSpike,
        anomaly_score_x100: 520,
        detail: String::from("ProcessedPromptTokens 85000/min + 429 burst"),
    });

    let res = evaluate_subscription_defense(&snap);
    let ap15 = res
        .attack_paths
        .iter()
        .find(|f| f.signature_id == "AP-15")
        .expect("AP-15 shadow-ai finding expected");
    assert_eq!(ap15.severity, AttackPathSeverity::Critical);
    assert!(ap15.requires_hil_approval);
    assert!(res
        .notifications
        .iter()
        .any(|n| n.title_en.contains("[AP-15]") && n.should_deliver_now));

    // 2. Benign planned single private deployment inside ActiveChangeWindow with no spike/exposure -> suppressed!
    let mut benign = sample_hardened_subscription();
    let priv_aoai = SecurityNode::hardened_default(
        "aoai-priv",
        SecurityNodeKind::AiEndpoint,
        "Microsoft.CognitiveServices/accounts",
        "rg-ai-planned",
        "aoai-priv",
    );
    benign.nodes.push(priv_aoai);
    benign.active_change_window = Some(ActiveChangeWindow {
        window_id: String::from("chg-ai-1"),
        scoped_resource_groups: vec![String::from("rg-ai-planned")],
        starts_at_ms: benign.observed_at_ms - 600_000,
        ends_at_ms: benign.observed_at_ms + 600_000,
    });
    benign.activity_signals.push(SecurityActivitySignal {
        signal_id: String::from("sig-planned-1"),
        event_time_ms: benign.observed_at_ms - 30_000,
        actor_id: String::from("spn-iac-release"),
        target_node_id: String::from("aoai-priv"),
        kind: ActivitySignalKind::UnapprovedAiResourceCreated,
        anomaly_score_x100: 300,
        detail: String::from("planned single AOAI rollout"),
    });
    let benign_res = evaluate_subscription_defense(&benign);
    assert!(!benign_res.attack_paths.iter().any(|f| f.signature_id == "AP-15"));
}

#[test]
fn unrelated_exposed_resources_do_not_use_up_the_search() {
    let node = |id: String, kind| SecurityNode::hardened_default(&id, kind, "type", "rg", &id);
    let route = |from: String, to: String| SecurityEdge {
        from,
        to,
        relation: SecurityRelation::CanRouteTo,
        detail: String::new(),
        port: None,
        privilege_level: String::new(),
    };
    let mut snap = SubscriptionSecuritySnapshot::new("sub", 1_750_000_000_000);
    for i in 0..3_000 {
        snap.nodes.push(node(format!("ip{i}"), SecurityNodeKind::PublicEndpoint));
        snap.nodes.push(node(format!("vm{i}"), SecurityNodeKind::ComputeWorkload));
        snap.edges.push(route(format!("ip{i}"), format!("vm{i}")));
    }
    snap.nodes.push(node(String::from("web"), SecurityNodeKind::PublicEndpoint));
    snap.nodes.push(node(String::from("app"), SecurityNodeKind::ComputeWorkload));
    snap.nodes.push(node(String::from("kv"), SecurityNodeKind::KeyVault));
    let mut open_kv = node(String::from("open-kv"), SecurityNodeKind::KeyVault);
    open_kv.is_internet_exposed = true;
    snap.nodes.push(open_kv);
    snap.edges.push(route(String::from("web"), String::from("app")));
    snap.edges.push(route(String::from("app"), String::from("kv")));

    let hops = |assessment: &SubscriptionDefenseAssessment| {
        let mut found: Vec<_> = assessment
            .attack_paths
            .iter()
            .filter(|f| f.signature_id == "AP-01")
            .map(|f| f.hop_node_ids.join(" "))
            .collect();
        found.sort();
        found
    };
    assert_eq!(hops(&evaluate_subscription_defense(&snap)), ["open-kv", "web app kv"]);

    // A budget that ends the search says so, and still keeps what is exposed directly.
    let budget = fdai_contracts::vuln_proof_contract::TraversalBudget::new(6, 1, 100);
    let (assessment, truncated) = evaluate_subscription_defense_within(&snap, budget);
    assert_eq!(hops(&assessment), ["open-kv"]);
    assert!(truncated);
}
