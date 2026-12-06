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
