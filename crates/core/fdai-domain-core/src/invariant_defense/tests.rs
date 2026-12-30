// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Comprehensive verification suite for `invariant_defense`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::invariant_defense::{
    ClockSkewInterval, ConservationLawKind, ExecutionPlane, InvariantDecision,
};

use super::conservation::{ConfounderClaim, TelemetryEvent};
use super::counterfactual::EnvironmentBaseline;
use super::digital_twin::{DigitalTwinGraph, TwinEdge, TwinNode};
use super::{InvariantDefenseEngine, InvariantDefenseInput};

fn make_skew(host: &str, skew_ms: i64, coverage: f64, af: bool) -> ClockSkewInterval {
    ClockSkewInterval {
        host_or_plane: String::from(host),
        skew_lower_bound_ms: -skew_ms.abs(),
        skew_upper_bound_ms: skew_ms.abs(),
        coverage_ratio_01: coverage,
        anti_forensics_observed: af,
    }
}

fn sample_hybrid_twin() -> DigitalTwinGraph {
    DigitalTwinGraph {
        nodes: vec![
            TwinNode {
                id: String::from("iis-edge-01"),
                kind: String::from("web_server"),
                privilege_tier: 1,
                is_entry_surface: true,
                is_crown_jewel: false,
            },
            TwinNode {
                id: String::from("svc_iis_pool"),
                kind: String::from("service_account"),
                privilege_tier: 2,
                is_entry_surface: false,
                is_crown_jewel: false,
            },
            TwinNode {
                id: String::from("adcs-ca-01"),
                kind: String::from("adcs"),
                privilege_tier: 3,
                is_entry_surface: false,
                is_crown_jewel: false,
            },
            TwinNode {
                id: String::from("DC01"),
                kind: String::from("domain_controller"),
                privilege_tier: 4,
                is_entry_surface: false,
                is_crown_jewel: true,
            },
        ],
        edges: vec![
            TwinEdge {
                edge_id: String::from("e-iis-svc"),
                from: String::from("iis-edge-01"),
                to: String::from("svc_iis_pool"),
                relation: String::from("runs_as"),
                business_impact_01: 0.70,
                is_monitored: true,
            },
            TwinEdge {
                edge_id: String::from("e-svc-adcs"),
                from: String::from("svc_iis_pool"),
                to: String::from("adcs-ca-01"),
                relation: String::from("enroll_esc1_template"),
                business_impact_01: 0.05,
                is_monitored: false,
            },
            TwinEdge {
                edge_id: String::from("e-adcs-dc01"),
                from: String::from("adcs-ca-01"),
                to: String::from("DC01"),
                relation: String::from("pkinit_domain_admin"),
                business_impact_01: 0.15,
                is_monitored: false,
            },
        ],
        hyper_edges: Vec::new(),
    }
}

#[test]
fn golden_ticket_high_coverage_confirms_while_low_coverage_honestly_abstains_with_max_eig_probe() {
    let tgs_without_tgt = TelemetryEvent {
        event_id: String::from("ev-4769-1"),
        plane: ExecutionPlane::OnPremOfflineDfir,
        tenant_or_domain: String::from("corp.local"),
        host_or_resource_id: String::from("DC01"),
        actor_principal: String::from("forged_da"),
        target_entity: String::from("cifs/FILESRV01"),
        action_kind: String::from("kerberos_tgs_4769"),
        event_time_ms: 1_760_000_050_000,
        knowledge_time_ms: 1_760_000_050_500,
        prior_birth_token_present: false,
        pivot_keys: vec![String::from("sid:S-1-5-21-1001-500")],
        ..Default::default()
    };

    // Case A: High coverage (98%) -> Golden Ticket confirmed
    let mut high_cov = InvariantDefenseInput::new(
        ExecutionPlane::OnPremOfflineDfir,
        vec![tgs_without_tgt.clone()],
    );
    high_cov
        .skew_map
        .insert(String::from("DC01"), make_skew("DC01", 1_000, 0.98, false));
    let report_high = InvariantDefenseEngine::evaluate(&high_cov);
    assert!(report_high.invariants_hold());
    assert_eq!(report_high.confirmed_attack_count, 1);
    assert_eq!(report_high.abstained_probe_count, 0);
    assert_eq!(
        report_high.consolidated_incidents[0].conservation_receipts[0].law,
        ConservationLawKind::InformationFlowNonInterference
    );

    // Case B: Low coverage (40%, no anti-forensics) -> Honest Abstention + Max-EIG probe
    let mut low_cov =
        InvariantDefenseInput::new(ExecutionPlane::OnPremOfflineDfir, vec![tgs_without_tgt]);
    low_cov
        .skew_map
        .insert(String::from("DC01"), make_skew("DC01", 1_000, 0.40, false));
    let report_low = InvariantDefenseEngine::evaluate(&low_cov);
    assert!(report_low.invariants_hold());
    assert_eq!(report_low.confirmed_attack_count, 0);
    assert_eq!(report_low.abstained_probe_count, 1);
    assert_eq!(
        report_low.consolidated_incidents[0].decision,
        InvariantDecision::AbstainNeedsProbe
    );
    assert!(
        report_low.epistemic_probe_plans[0].expected_information_gain_bits > 0.5,
        "Max-EIG probe must carry substantial information gain"
    );
    assert!(!report_low.epistemic_probe_plans[0].execution_authority);
}

#[test]
fn clock_skew_protects_benign_cross_host_ordering_while_catching_true_ntfs_timestomp() {
    // Benign cross-host events within combined 5s clock skew -> 0% FP!
    let ev_parent = TelemetryEvent {
        event_id: String::from("ev-dc-1"),
        plane: ExecutionPlane::OnPremOfflineDfir,
        host_or_resource_id: String::from("DC01"),
        actor_principal: String::from("alice"),
        target_entity: String::from("APP01"),
        action_kind: String::from("kerberos_tgt_4768"),
        event_time_ms: 100_000,
        knowledge_time_ms: 100_100,
        ..Default::default()
    };
    let ev_child_skewed = TelemetryEvent {
        event_id: String::from("ev-app-1"),
        plane: ExecutionPlane::OnPremOfflineDfir,
        host_or_resource_id: String::from("APP01"),
        actor_principal: String::from("alice"),
        target_entity: String::from("APP01"),
        action_kind: String::from("service_read"),
        event_time_ms: 97_500, // 2.5s earlier than DC01 due to skew, within 2s+3s=5s tolerance
        knowledge_time_ms: 100_200,
        causal_parent_ids: vec![String::from("ev-dc-1")],
        ..Default::default()
    };

    let mut skew_in = InvariantDefenseInput::new(
        ExecutionPlane::OnPremOfflineDfir,
        vec![ev_parent, ev_child_skewed],
    );
    skew_in
        .skew_map
        .insert(String::from("DC01"), make_skew("DC01", 2_000, 1.0, false));
    skew_in
        .skew_map
        .insert(String::from("APP01"), make_skew("APP01", 3_000, 1.0, false));
    let skew_rep = InvariantDefenseEngine::evaluate(&skew_in);
    assert!(skew_rep.invariants_hold());
    assert_eq!(skew_rep.confirmed_attack_count, 0, "Skew must not cause FP");

    // Genuine NTFS $SI vs $FN Timestomp (backdated by 45 days)
    let ev_timestomp = TelemetryEvent {
        event_id: String::from("ev-ntfs-1"),
        plane: ExecutionPlane::OnPremOfflineDfir,
        host_or_resource_id: String::from("WEB01"),
        actor_principal: String::from("webshell_svc"),
        target_entity: String::from("C:\\inetpub\\wwwroot\\cmd.aspx"),
        action_kind: String::from("file_write_ntfs"),
        event_time_ms: 1_756_000_000_000,        // forged $SI
        secondary_timestamp_ms: Some(1_760_000_000_000), // immutable $FN
        knowledge_time_ms: 1_760_000_005_000,
        ..Default::default()
    };
    let ts_in = InvariantDefenseInput::new(ExecutionPlane::OnPremOfflineDfir, vec![ev_timestomp]);
    let ts_rep = InvariantDefenseEngine::evaluate(&ts_in);
    assert!(ts_rep.invariants_hold());
    assert_eq!(ts_rep.confirmed_attack_count, 1);
    assert_eq!(
        ts_rep.consolidated_incidents[0].conservation_receipts[0].law,
        ConservationLawKind::NoMiracleBitemporalCausality
    );
}

#[test]
fn confounder_falsifier_suppresses_verified_maintenance_and_catches_spoofed_patch_tuesday_attacker() {
    // 1. Out-of-band verified Patch Tuesday / CI/CD / Backup -> 0% FP
    let benign_patch = TelemetryEvent {
        event_id: String::from("ev-patch-ok"),
        plane: ExecutionPlane::CloudControlAndData,
        host_or_resource_id: String::from("sub-prod-01"),
        actor_principal: String::from("sp-signed-ci-deployer"),
        target_entity: String::from("rg-prod-app"),
        action_kind: String::from("signed_ci_deploy"),
        event_time_ms: 1_760_100_000_000,
        knowledge_time_ms: 1_760_100_001_000,
        privilege_level: 2,
        parent_privilege_level: Some(1),
        has_verified_grant_or_elevation: false,
        in_change_window: true,
        confounder_claim: Some(ConfounderClaim {
            label: String::from("patch_tuesday"),
            ticket_or_attestation_id: Some(String::from("CHG-2026-9912-SIG")),
            out_of_band_corroborated: true,
        }),
        command_or_api_tokens: vec![String::from("patch_verify"), String::from("signed_ci_deploy")],
        ..Default::default()
    };
    let benign_rep = InvariantDefenseEngine::evaluate(&InvariantDefenseInput::new(
        ExecutionPlane::CloudControlAndData,
        vec![benign_patch],
    ));
    assert!(benign_rep.invariants_hold());
    assert_eq!(benign_rep.confirmed_attack_count, 0);

    // 2. Spoofed Patch Tuesday attacker (NO out-of-band attestation + privilege jump + secret egress)
    let spoofed_attack = TelemetryEvent {
        event_id: String::from("ev-spoof-1"),
        plane: ExecutionPlane::CloudControlAndData,
        host_or_resource_id: String::from("sub-prod-01"),
        actor_principal: String::from("svc-fake-patcher"),
        target_entity: String::from("https://evil-drop.example/exfil"),
        action_kind: String::from("secret_export"),
        event_time_ms: 1_760_100_010_000,
        knowledge_time_ms: 1_760_100_011_000,
        privilege_level: 4,
        parent_privilege_level: Some(1),
        has_verified_grant_or_elevation: false,
        taint_sensitivity: 3,
        destination_trust: 0,
        physical_activity_units: 250.0,
        audit_logged_units: 2.0,
        in_change_window: true,
        confounder_claim: Some(ConfounderClaim {
            label: String::from("patch_tuesday"),
            ticket_or_attestation_id: None,
            out_of_band_corroborated: false,
        }),
        command_or_api_tokens: vec![
            String::from("keyvault_secret_bulk"),
            String::from("azcopy"),
            String::from("disable_diag"),
        ],
        ..Default::default()
    };
    let spoof_rep = InvariantDefenseEngine::evaluate(&InvariantDefenseInput::new(
        ExecutionPlane::CloudControlAndData,
        vec![spoofed_attack],
    ));
    assert!(spoof_rep.invariants_hold());
    assert_eq!(spoof_rep.confirmed_attack_count, 1);
    assert!(spoof_rep.consolidated_incidents[0]
        .counterfactual
        .confounder_spoofing_detected);
    assert!(
        spoof_rep.consolidated_incidents[0]
            .irl_score
            .as_ref()
            .is_some_and(|s| s.change_window_multiplier > 1.0)
    );
}

#[test]
fn noisy_multistage_lotl_campaign_consolidates_into_exactly_one_incident_with_min_cut_and_hybrid_fusion() -> Result<(), String> {
    // 10 chained events from 1 On-Premises LOTL + Ransomware + ADCS campaign -> MUST emit EXACTLY 1 incident (0% Over-Alert!)
    let base_ts = 1_760_200_000_000_i64;
    let pivot = String::from("upn:compromised.admin@corp.local");
    let cmds = [
        ("ev-1", "iis-edge-01", "svc_iis_pool", "nltest", false, 1, 1, 0.0, 0.0),
        ("ev-2", "iis-edge-01", "adcs-ca-01", "bloodhound", false, 2, 1, 0.0, 0.0),
        ("ev-3", "adcs-ca-01", "DC01", "procdump lsass", false, 3, 2, 0.0, 0.0),
        ("ev-4", "DC01", "DC01", "dcsync ntds", false, 4, 2, 40.0, 1.0),
        ("ev-5", "DC01", "FILESRV01", "wmic lateral_exec", false, 4, 4, 0.0, 0.0),
        ("ev-6", "FILESRV01", "FILESRV01", "wevtutil clear_log", true, 4, 4, 150.0, 0.0),
        ("ev-7", "FILESRV01", "FILESRV01", "vssadmin shadow_delete", true, 4, 4, 80.0, 0.0),
        ("ev-8", "FILESRV01", "external-s3", "rclone exfil", false, 4, 4, 500.0, 0.0),
    ];

    let mut events = Vec::new();
    for (i, (id, host, target, cmd, af, priv_l, parent_p, phys, logged)) in cmds.iter().enumerate() {
        events.push(TelemetryEvent {
            event_id: String::from(*id),
            plane: ExecutionPlane::OnPremOfflineDfir,
            tenant_or_domain: String::from("corp.local"),
            host_or_resource_id: String::from(*host),
            actor_principal: String::from("svc_iis_pool"),
            target_entity: String::from(*target),
            action_kind: String::from(*cmd),
            event_time_ms: base_ts + (i as i64) * 30_000,
            knowledge_time_ms: base_ts + (i as i64) * 30_000 + 500,
            privilege_level: *priv_l,
            parent_privilege_level: Some(*parent_p),
            has_verified_grant_or_elevation: *priv_l == *parent_p,
            taint_sensitivity: if *cmd == "rclone exfil" { 3 } else { 1 },
            destination_trust: if *cmd == "rclone exfil" { 0 } else { 2 },
            physical_activity_units: *phys,
            audit_logged_units: *logged,
            anti_forensics_signal: *af,
            pivot_keys: vec![pivot.clone()],
            causal_parent_ids: if i > 0 {
                vec![String::from(cmds[i - 1].0)]
            } else {
                Vec::new()
            },
            command_or_api_tokens: cmd.split_whitespace().map(String::from).collect(),
            ..Default::default()
        });
    }

    let mut onprem_input = InvariantDefenseInput::new(ExecutionPlane::OnPremOfflineDfir, events);
    onprem_input.twin_graph = sample_hybrid_twin();
    let onprem_rep = InvariantDefenseEngine::evaluate(&onprem_input);
    assert!(onprem_rep.invariants_hold());
    assert_eq!(
        onprem_rep.confirmed_attack_count, 1,
        "8 chained attack events must consolidate into EXACTLY 1 root-cause incident (0% Over-Alert)"
    );
    let inc = &onprem_rep.consolidated_incidents[0];
    assert_eq!(inc.merged_raw_signal_count, 8);
    assert_eq!(inc.suppressed_duplicate_count, 7);
    assert!(onprem_rep.twin_invariants.iter().any(|t| t.matched_in_second_pass));

    // Verify Min-Cut Containment severs all discovered attack paths in <= 3 cuts with minimal impact
    let cut = inc
        .containment_plan
        .as_ref()
        .ok_or("Confirmed attack with Twin graph must have Min-Cut plan")?;
    assert!(cut.invariants_hold());
    assert_eq!(cut.residual_attack_paths_after, 0);
    assert!(cut.cuts.len() <= 3);
    assert_eq!(
        cut.cuts[0].edge_id, "e-svc-adcs",
        "Min-Cut must prefer lowest business-impact chokepoint (0.05 vs 0.70)"
    );

    // Hybrid On-Prem -> Cloud Kill-Chain Fusion
    let cloud_event = TelemetryEvent {
        event_id: String::from("ev-cloud-kv-1"),
        plane: ExecutionPlane::CloudControlAndData,
        tenant_or_domain: String::from("tenant-corp"),
        host_or_resource_id: String::from("kv-prod-01"),
        actor_principal: String::from("compromised.admin@corp.local"),
        target_entity: String::from("https://attacker-blob.example/dump"),
        action_kind: String::from("secret_export"),
        event_time_ms: base_ts + 600_000,
        knowledge_time_ms: base_ts + 601_000,
        taint_sensitivity: 3,
        destination_trust: 0,
        has_verified_grant_or_elevation: false,
        physical_activity_units: 120.0,
        audit_logged_units: 1.0,
        pivot_keys: vec![pivot],
        ..Default::default()
    };
    let mut cloud_input = InvariantDefenseInput::new(
        ExecutionPlane::CloudControlAndData,
        vec![cloud_event],
    );
    cloud_input.external_plane_receipts = inc.conservation_receipts.clone();
    let cloud_rep = InvariantDefenseEngine::evaluate(&cloud_input);
    assert!(cloud_rep.invariants_hold());
    assert_eq!(cloud_rep.confirmed_attack_count, 1);
    assert!(
        !cloud_rep.hybrid_fusion_links.is_empty(),
        "Hybrid On-Prem->Cloud pivot must fuse receipts across planes"
    );
    assert!(cloud_rep.hybrid_fusion_links[0].clock_skew_safe);
    Ok(())
}

#[test]
fn full_confusion_matrix_achieves_zero_fn_zero_fp_zero_over_alerting() {
    // Mine benign baseline first
    let baseline_events = vec![
        TelemetryEvent {
            event_id: String::from("base-1"),
            host_or_resource_id: String::from("APP01"),
            actor_principal: String::from("ops_admin"),
            target_entity: String::from("APP01"),
            action_kind: String::from("health_probe"),
            privilege_level: 2,
            parent_privilege_level: Some(2),
            ..Default::default()
        },
        TelemetryEvent {
            event_id: String::from("base-2"),
            host_or_resource_id: String::from("DB01"),
            actor_principal: String::from("backup_svc"),
            target_entity: String::from("DB01"),
            action_kind: String::from("backup_verify"),
            privilege_level: 2,
            parent_privilege_level: Some(2),
            ..Default::default()
        },
    ];
    let baseline = EnvironmentBaseline::mine_from_benign_events(&baseline_events);

    // 6 distinct attack scenarios (Cloud + On-Prem)
    let attack_scenarios: Vec<Vec<TelemetryEvent>> = vec![
        // A1: Cloud zero-day secret exfiltration
        vec![TelemetryEvent {
            event_id: String::from("a1-1"),
            plane: ExecutionPlane::CloudControlAndData,
            host_or_resource_id: String::from("kv-01"),
            actor_principal: String::from("rogue-sp-1"),
            target_entity: String::from("external-sink"),
            action_kind: String::from("secret_export"),
            event_time_ms: 10_000,
            taint_sensitivity: 3,
            destination_trust: 0,
            has_verified_grant_or_elevation: false,
            ..Default::default()
        }],
        // A2: On-Prem Golden Ticket
        vec![TelemetryEvent {
            event_id: String::from("a2-1"),
            plane: ExecutionPlane::OnPremOfflineDfir,
            host_or_resource_id: String::from("DC01"),
            actor_principal: String::from("forged_admin"),
            target_entity: String::from("cifs/DC01"),
            action_kind: String::from("kerberos_tgs_4769"),
            event_time_ms: 20_000,
            prior_birth_token_present: false,
            ..Default::default()
        }],
        // A3: Capability jump user -> SYSTEM without elevation
        vec![TelemetryEvent {
            event_id: String::from("a3-1"),
            plane: ExecutionPlane::OnPremOfflineDfir,
            host_or_resource_id: String::from("WKSTN09"),
            actor_principal: String::from("lowpriv_user"),
            target_entity: String::from("lsass.exe"),
            action_kind: String::from("token_impersonate"),
            event_time_ms: 30_000,
            privilege_level: 4,
            parent_privilege_level: Some(1),
            has_verified_grant_or_elevation: false,
            ..Default::default()
        }],
        // A4: NTFS Timestomp
        vec![TelemetryEvent {
            event_id: String::from("a4-1"),
            plane: ExecutionPlane::OnPremOfflineDfir,
            host_or_resource_id: String::from("EXCH01"),
            actor_principal: String::from("exch_anon"),
            target_entity: String::from("owa_shell.aspx"),
            action_kind: String::from("file_write"),
            event_time_ms: 1_000_000,
            secondary_timestamp_ms: Some(9_000_000),
            ..Default::default()
        }],
        // A5: Anti-forensics log wipe + physical egress residual
        vec![TelemetryEvent {
            event_id: String::from("a5-1"),
            plane: ExecutionPlane::OnPremOfflineDfir,
            host_or_resource_id: String::from("FILE02"),
            actor_principal: String::from("intruder_b"),
            target_entity: String::from("Security.evtx"),
            action_kind: String::from("event_1102_clear"),
            event_time_ms: 50_000,
            physical_activity_units: 320.0,
            audit_logged_units: 0.0,
            anti_forensics_signal: true,
            ..Default::default()
        }],
        // A6: Multi-event obfuscated/LOTL campaign (3 chained events -> must consolidate to 1!)
        vec![
            TelemetryEvent {
                event_id: String::from("a6-1"),
                plane: ExecutionPlane::OnPremOfflineDfir,
                host_or_resource_id: String::from("WKSTN11"),
                actor_principal: String::from("lotl_actor"),
                target_entity: String::from("DC01"),
                action_kind: String::from("obfuscated_step_1"),
                event_time_ms: 60_000,
                command_or_api_tokens: vec![String::from("bin_alpha")],
                ..Default::default()
            },
            TelemetryEvent {
                event_id: String::from("a6-2"),
                plane: ExecutionPlane::OnPremOfflineDfir,
                host_or_resource_id: String::from("WKSTN11"),
                actor_principal: String::from("lotl_actor"),
                target_entity: String::from("lsass"),
                action_kind: String::from("obfuscated_step_2"),
                event_time_ms: 70_000,
                privilege_level: 3,
                parent_privilege_level: Some(1),
                has_verified_grant_or_elevation: false,
                taint_sensitivity: 3,
                causal_parent_ids: vec![String::from("a6-1")],
                command_or_api_tokens: vec![String::from("bin_beta")],
                ..Default::default()
            },
            TelemetryEvent {
                event_id: String::from("a6-3"),
                plane: ExecutionPlane::OnPremOfflineDfir,
                host_or_resource_id: String::from("WKSTN11"),
                actor_principal: String::from("lotl_actor"),
                target_entity: String::from("ext-host"),
                action_kind: String::from("obfuscated_step_3"),
                event_time_ms: 80_000,
                taint_sensitivity: 3,
                destination_trust: 0,
                has_verified_grant_or_elevation: false,
                information_bits_extracted: 128.0,
                causal_parent_ids: vec![String::from("a6-2")],
                command_or_api_tokens: vec![String::from("bin_gamma")],
                ..Default::default()
            },
        ],
    ];

    // 6 distinct benign-chaos / skew / missing-coverage scenarios
    let benign_scenarios: Vec<(Vec<TelemetryEvent>, BTreeMap<String, ClockSkewInterval>)> = vec![
        // B1: Routine single admin recon command (`whoami`)
        (
            vec![TelemetryEvent {
                event_id: String::from("b1-1"),
                host_or_resource_id: String::from("APP01"),
                actor_principal: String::from("ops_admin"),
                target_entity: String::from("APP01"),
                action_kind: String::from("whoami"),
                command_or_api_tokens: vec![String::from("whoami")],
                privilege_level: 2,
                parent_privilege_level: Some(2),
                ..Default::default()
            }],
            BTreeMap::new(),
        ),
        // B2: Out-of-band verified Patch Tuesday maintenance
        (
            vec![TelemetryEvent {
                event_id: String::from("b2-1"),
                host_or_resource_id: String::from("APP01"),
                actor_principal: String::from("sccm_patcher"),
                target_entity: String::from("APP01"),
                action_kind: String::from("windows_update"),
                in_change_window: true,
                confounder_claim: Some(ConfounderClaim {
                    label: String::from("patch_tuesday"),
                    ticket_or_attestation_id: Some(String::from("CHG-100")),
                    out_of_band_corroborated: true,
                }),
                ..Default::default()
            }],
            BTreeMap::new(),
        ),
        // B3: Out-of-band verified Backup transfer to trusted internal vault
        (
            vec![TelemetryEvent {
                event_id: String::from("b3-1"),
                host_or_resource_id: String::from("DB01"),
                actor_principal: String::from("backup_svc"),
                target_entity: String::from("vault-internal"),
                action_kind: String::from("backup_verify"),
                taint_sensitivity: 2,
                destination_trust: 2,
                physical_activity_units: 500.0,
                audit_logged_units: 495.0,
                confounder_claim: Some(ConfounderClaim {
                    label: String::from("backup_job"),
                    ticket_or_attestation_id: Some(String::from("BKP-77")),
                    out_of_band_corroborated: true,
                }),
                ..Default::default()
            }],
            BTreeMap::new(),
        ),
        // B4: Valid Kerberos 4768 TGT followed by 4769 TGS
        (
            vec![
                TelemetryEvent {
                    event_id: String::from("b4-tgt"),
                    plane: ExecutionPlane::OnPremOfflineDfir,
                    host_or_resource_id: String::from("DC01"),
                    actor_principal: String::from("bob"),
                    target_entity: String::from("krbtgt"),
                    action_kind: String::from("kerberos_tgt_4768"),
                    event_time_ms: 100_000,
                    ..Default::default()
                },
                TelemetryEvent {
                    event_id: String::from("b4-tgs"),
                    plane: ExecutionPlane::OnPremOfflineDfir,
                    host_or_resource_id: String::from("DC01"),
                    actor_principal: String::from("bob"),
                    target_entity: String::from("cifs/FILE01"),
                    action_kind: String::from("kerberos_tgs_4769"),
                    event_time_ms: 105_000,
                    prior_birth_token_present: false, // verified by TGT in same batch!
                    ..Default::default()
                },
            ],
            BTreeMap::new(),
        ),
        // B5: Missing DC coverage (35%) without anti-forensics -> Abstain, 0 FP!
        (
            vec![TelemetryEvent {
                event_id: String::from("b5-1"),
                plane: ExecutionPlane::OnPremOfflineDfir,
                host_or_resource_id: String::from("DC02"),
                actor_principal: String::from("charlie"),
                target_entity: String::from("cifs/APP02"),
                action_kind: String::from("kerberos_tgs_4769"),
                event_time_ms: 200_000,
                prior_birth_token_present: false,
                ..Default::default()
            }],
            BTreeMap::from([(String::from("DC02"), make_skew("DC02", 1_000, 0.35, false))]),
        ),
        // B6: Authorized PIM elevation with verified grant
        (
            vec![TelemetryEvent {
                event_id: String::from("b6-1"),
                plane: ExecutionPlane::CloudControlAndData,
                host_or_resource_id: String::from("sub-01"),
                actor_principal: String::from("sec_eng"),
                target_entity: String::from("rg-01"),
                action_kind: String::from("pim_activate"),
                privilege_level: 3,
                parent_privilege_level: Some(1),
                has_verified_grant_or_elevation: true,
                ..Default::default()
            }],
            BTreeMap::new(),
        ),
    ];

    let mut fn_count = 0_usize;
    let mut fp_count = 0_usize;
    let mut over_alert_excess = 0_usize;

    for scenario in attack_scenarios {
        let plane = scenario[0].plane;
        let mut inp = InvariantDefenseInput::new(plane, scenario);
        inp.baseline = baseline.clone();
        let rep = InvariantDefenseEngine::evaluate(&inp);
        assert!(rep.invariants_hold());
        if rep.confirmed_attack_count == 0 {
            fn_count += 1;
        } else if rep.confirmed_attack_count > 1 {
            over_alert_excess += rep.confirmed_attack_count - 1;
        }
    }

    for (scenario, skew) in benign_scenarios {
        let plane = scenario[0].plane;
        let mut inp = InvariantDefenseInput::new(plane, scenario);
        inp.baseline = baseline.clone();
        inp.skew_map = skew;
        let rep = InvariantDefenseEngine::evaluate(&inp);
        assert!(rep.invariants_hold());
        if rep.confirmed_attack_count > 0 {
            fp_count += rep.confirmed_attack_count;
        }
    }

    assert_eq!(fn_count, 0, "False Negative rate MUST be 0%");
    assert_eq!(fp_count, 0, "False Positive rate MUST be 0%");
    assert_eq!(over_alert_excess, 0, "Over-Alerting rate MUST be 0%");
}
