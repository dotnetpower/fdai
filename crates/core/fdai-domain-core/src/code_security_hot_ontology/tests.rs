// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn chained_medium_ssrf_to_mi_to_keyvault_escalates_to_toxic_p0_and_ranks_min_cut() {
    let nodes = vec![
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/aks/prod-api"),
            name: String::from("prod-api"),
            resource_type: String::from("Microsoft.ContainerService/managedClusters"),
            internet_exposed: true,
            waf_protected: None,
            network_policy_enforced: Some(false),
            is_crown_jewel: false,
            repo_hint: String::from("dotnetpower/fdai"),
            image_digest: String::from("sha256:abc123"),
        },
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/mi/prod-api-mi"),
            name: String::from("prod-api-mi"),
            resource_type: String::from("Microsoft.ManagedIdentity/userAssignedIdentities"),
            internet_exposed: false,
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            is_crown_jewel: false,
            repo_hint: String::new(),
            image_digest: String::new(),
        },
        OntologySecurityNode {
            resource_id: String::from("/subs/s1/kv/prod-secrets-kv"),
            name: String::from("prod-secrets-kv"),
            resource_type: String::from("Microsoft.KeyVault/vaults"),
            internet_exposed: false,
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            is_crown_jewel: true,
            repo_hint: String::new(),
            image_digest: String::new(),
        },
    ];
    let edges = vec![
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/aks/prod-api"),
            dst_id: String::from("/subs/s1/mi/prod-api-mi"),
            relation_type: String::from("USES_IDENTITY"),
            inhibitor_key: Some(String::from("netpol:/subs/s1/aks/prod-api")),
        },
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/mi/prod-api-mi"),
            dst_id: String::from("/subs/s1/kv/prod-secrets-kv"),
            relation_type: String::from("HAS_KEYVAULT_SECRETS_OFFICER"),
            inhibitor_key: None,
        },
    ];
    let findings = vec![
        SecurityFindingSignal {
            finding_id: String::from("CS-SSRF-01"),
            rule_id: String::from("fdai-ql/cloud-metadata-imds"),
            repository: String::from("dotnetpower/fdai"),
            severity: String::from("medium"),
            cvss_score: Some(6.5),
            is_kev: false,
            s1_confidence: 0.85,
            code_flow_steps: 3,
            smt_verified: true,
            code_or_elf_reachable: true,
            image_digest: String::from("sha256:abc123"),
            package_name: String::from("curl"),
            has_competing_sanitizer_hypothesis: false,
            repeated_unimproved_scans: 0,
            ..SecurityFindingSignal::default()
        },
        SecurityFindingSignal {
            finding_id: String::from("CS-SCA-02"),
            rule_id: String::from("CVE-2023-38545"),
            repository: String::from("dotnetpower/fdai"),
            severity: String::from("high"),
            cvss_score: Some(8.1),
            is_kev: true,
            s1_confidence: 0.90,
            code_flow_steps: 2,
            smt_verified: true,
            code_or_elf_reachable: true,
            image_digest: String::from("sha256:abc123"),
            package_name: String::from("libcurl"),
            has_competing_sanitizer_hypothesis: false,
            repeated_unimproved_scans: 3,
            ..SecurityFindingSignal::default()
        },
    ];

    let report = discover_chained_attack_paths(&findings, &nodes, &edges, 0.10);
    assert_eq!(report.attack_paths.len(), 2);
    let ssrf_path = report
        .attack_paths
        .iter()
        .find(|p| p.finding_id == "CS-SSRF-01");
    assert!(ssrf_path.is_some());
    if let Some(p) = ssrf_path {
        assert!(p.escalated_to_toxic_p0);
        assert_eq!(p.escalated_severity, "critical");
        assert_eq!(p.hop_count, 3);
        assert_eq!(p.crown_jewel_target, "prod-secrets-kv");
        assert!(p.inhibited_controls.is_empty());
        assert!(p.uncertain_controls.iter().any(|u| u.contains("waf_unobserved")));
    }

    assert!(!report.counterfactual_remediations.is_empty());
    let best = &report.counterfactual_remediations[0];
    assert!(best.is_min_cut_candidate);
    assert_eq!(best.paths_severed, 2);
    assert!(best.risk_reduction_pct >= 99.0);
    assert!(best.uncertain_edges >= 1, "unobserved WAF must propagate as uncertain_edges in Rung-2 receipt");
    assert!(!best.execution_authority);

    assert!(report.calibration.zombie_habit_veto);
    assert!(report.calibration.paradigm_shift_required);
    assert!(!report.calibration.execution_authority);
    assert_eq!(report.calibration.self_reward, 0.0);
    assert!(!report.calibration.phenomenal_consciousness_proven);
}

#[test]
fn hot_blocks_unignited_overclaim_and_enforces_subtractive_only_gate() {
    let overclaim = SecurityFindingSignal {
        finding_id: String::from("CS-OVERCLAIM-1"),
        rule_id: String::from("fdai-ql/weak-heuristic"),
        repository: String::from("unknown-repo"),
        severity: String::from("low"),
        cvss_score: None,
        is_kev: false,
        s1_confidence: 0.96,
        code_flow_steps: 0,
        smt_verified: false,
        code_or_elf_reachable: false,
        image_digest: String::new(),
        package_name: String::new(),
        has_competing_sanitizer_hypothesis: true,
        repeated_unimproved_scans: 0,
        ..SecurityFindingSignal::default()
    };
    let v = evaluate_finding_hot_verdict(&overclaim, 0, 0.20, 42);
    assert!(v.misrepresentation_blocked, "unignited 0.96 S1 claim must be blocked");
    assert!(v.calibrated_confidence <= 0.35);
    assert!(v.downgraded, "subtractive gate must downgrade Auto -> Hil/Abstain");
    assert_ne!(v.adjusted_verdict, "auto");
    assert!(!v.execution_authority);
    assert_eq!(v.self_reward, 0.0);
    assert!(!v.phenomenal_consciousness_proven);
}

#[test]
fn cyclic_ontology_graph_terminates_cleanly_without_infinite_loop() {
    let nodes = vec![
        OntologySecurityNode {
            resource_id: String::from("n1"),
            name: String::from("app"),
            resource_type: String::from("aks"),
            internet_exposed: true,
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            is_crown_jewel: false,
            repo_hint: String::from("app"),
            image_digest: String::new(),
        },
        OntologySecurityNode {
            resource_id: String::from("n2"),
            name: String::from("svc"),
            resource_type: String::from("aks"),
            internet_exposed: false,
            waf_protected: Some(false),
            network_policy_enforced: Some(false),
            is_crown_jewel: false,
            repo_hint: String::new(),
            image_digest: String::new(),
        },
    ];
    let edges = vec![
        OntologySecurityEdge {
            src_id: String::from("n1"),
            dst_id: String::from("n2"),
            relation_type: String::from("CALLS"),
            inhibitor_key: None,
        },
        OntologySecurityEdge {
            src_id: String::from("n2"),
            dst_id: String::from("n1"),
            relation_type: String::from("CALLS"),
            inhibitor_key: None,
        },
    ];
    let sig = SecurityFindingSignal {
        finding_id: String::from("CS-CYC"),
        rule_id: String::from("fdai-ql/ssrf"),
        repository: String::from("app"),
        severity: String::from("high"),
        s1_confidence: 0.8,
        code_flow_steps: 2,
        smt_verified: true,
        code_or_elf_reachable: true,
        ..SecurityFindingSignal::default()
    };
    let rep = discover_chained_attack_paths(&[sig], &nodes, &edges, f64::NAN);
    assert!(rep.attack_paths.is_empty());
    assert!(rep.calibration.rolling_brier_ema.is_finite());
}

#[test]
fn wave9_inverted_anchor_index_greedy_kcut_and_brier_settlement() {
    // 1. Real External Holdout Brier Calibration
    let outcomes = vec![
        AdjudicationOutcomeSignal { predicted_confidence: 0.90, confirmed_true_positive: true },
        AdjudicationOutcomeSignal { predicted_confidence: 0.85, confirmed_true_positive: true },
        AdjudicationOutcomeSignal { predicted_confidence: 0.80, confirmed_true_positive: false },
    ];
    let (brier, settled, src) = compute_adjudication_brier_ema(&outcomes, 0.14);
    assert_eq!(settled, 3);
    assert_eq!(src, "live_adjudication_holdout");
    assert!(brier > 0.01 && brier < 0.50);

    // 2. Two-Phase Pre-Registration & External Settlement (`self_reward == 0.0`)
    let mut cal_state = HotDomainCalibrationState::new("code-security-hot-ontology");
    let ticket_opt = create_security_prereg_ticket(
        &mut cal_state,
        101,
        "prod-api",
        "patch_base_image",
        0.85,
        0.70,
        1_700_000_000_000,
    );
    assert!(ticket_opt.is_some());
    if let Some(ticket) = ticket_opt {
        assert!(!ticket.execution_authority);
        let settled_receipt = settle_security_prereg_ticket(
            &mut cal_state,
            ticket.ticket_id,
            "prod-api",
            1.80,
            0.20,
            "post-scan-commit-abc",
            1_700_000_060_000,
        );
        assert!(settled_receipt.pre_registration_verified);
        assert!(settled_receipt.external_holdout_evaluated);
        assert!(settled_receipt.verified_gain);
        assert_eq!(settled_receipt.self_reward, 0.0);
        assert!(!settled_receipt.execution_authority);
    }

    // 3. Scale Performance + Greedy K-Cut across 2 disjoint attack subgraphs + 400 distractor nodes
    let mut nodes: Vec<OntologySecurityNode> = (0..400)
        .map(|i| OntologySecurityNode {
            resource_id: format!("/subs/s1/rg-noise/node-{i}"),
            name: format!("noise-svc-{i}"),
            resource_type: String::from("Microsoft.Network/virtualNetworks"),
            ..OntologySecurityNode::default()
        })
        .collect();
    nodes.push(OntologySecurityNode {
        resource_id: String::from("/subs/s1/aks/alpha-web"),
        name: String::from("alpha-web"),
        resource_type: String::from("Microsoft.ContainerService/managedClusters"),
        internet_exposed: true,
        waf_protected: None,
        network_policy_enforced: Some(false),
        repo_hint: String::from("org/alpha-web"),
        ..OntologySecurityNode::default()
    });
    nodes.push(OntologySecurityNode {
        resource_id: String::from("/subs/s1/kv/alpha-kv"),
        name: String::from("alpha-kv"),
        resource_type: String::from("Microsoft.KeyVault/vaults"),
        is_crown_jewel: true,
        ..OntologySecurityNode::default()
    });
    nodes.push(OntologySecurityNode {
        resource_id: String::from("/subs/s1/aks/beta-pay"),
        name: String::from("beta-pay"),
        resource_type: String::from("Microsoft.ContainerService/managedClusters"),
        internet_exposed: true,
        waf_protected: None,
        network_policy_enforced: Some(false),
        repo_hint: String::from("org/beta-pay"),
        ..OntologySecurityNode::default()
    });
    nodes.push(OntologySecurityNode {
        resource_id: String::from("/subs/s1/sql/beta-db"),
        name: String::from("beta-db"),
        resource_type: String::from("Microsoft.DBforPostgreSQL/flexibleServers"),
        is_crown_jewel: true,
        ..OntologySecurityNode::default()
    });
    let edges = vec![
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/aks/alpha-web"),
            dst_id: String::from("/subs/s1/kv/alpha-kv"),
            relation_type: String::from("ACCESSES"),
            inhibitor_key: None,
        },
        OntologySecurityEdge {
            src_id: String::from("/subs/s1/aks/beta-pay"),
            dst_id: String::from("/subs/s1/sql/beta-db"),
            relation_type: String::from("ACCESSES"),
            inhibitor_key: None,
        },
    ];
    let mut findings = vec![
        SecurityFindingSignal {
            finding_id: String::from("F-ALPHA"),
            rule_id: String::from("fdai-ql/ssrf"),
            repository: String::from("alpha-web"),
            severity: String::from("high"),
            s1_confidence: 0.88,
            code_flow_steps: 2,
            smt_verified: true,
            code_or_elf_reachable: true,
            ..SecurityFindingSignal::default()
        },
        SecurityFindingSignal {
            finding_id: String::from("F-BETA"),
            rule_id: String::from("fdai-ql/sqli"),
            repository: String::from("beta-pay"),
            severity: String::from("critical"),
            s1_confidence: 0.92,
            code_flow_steps: 3,
            smt_verified: true,
            code_or_elf_reachable: true,
            ..SecurityFindingSignal::default()
        },
    ];
    for i in 0..80 {
        findings.push(SecurityFindingSignal {
            finding_id: format!("F-NOISE-{i}"),
            rule_id: String::from("fdai-ql/weak-hash"),
            repository: format!("unmapped-repo-{i}"),
            severity: String::from("low"),
            s1_confidence: 0.6,
            ..SecurityFindingSignal::default()
        });
    }
    let rep = discover_chained_attack_paths_with_calibration(&findings, &nodes, &edges, brier, settled, &src);
    assert_eq!(rep.attack_paths.len(), 2);
    assert_eq!(rep.min_cut_bundles.len(), 2, "2 disjoint paths require k=1 and k=2 greedy cut bundles");
    assert!(rep.min_cut_bundles[0].combined_risk_reduction_pct < 100.0);
    assert!(rep.min_cut_bundles[1].combined_risk_reduction_pct >= 99.9);
    assert_eq!(rep.calibration.brier_source, "live_adjudication_holdout");
    assert_eq!(rep.calibration.settled_tickets_count, 3);
    assert!(rep.calibration.evaluation_elapsed_us < 250_000, "O(1) inverted index must stay fast");

    // 4. Wave-10 Reverse Crown-Jewel Blast Radius & Temporal Attack-Path Drift
    assert_eq!(rep.crown_jewel_blast_radius.len(), 2);
    assert!(rep.crown_jewel_blast_radius.iter().any(|c| c.crown_jewel_name == "alpha-kv" && c.min_hop_distance == 2));
    let drift_regressed = diff_hot_attack_paths(&rep.attack_paths[..1], &rep.attack_paths, 0.10, 0.14);
    assert!(drift_regressed.security_posture_regressed);
    assert_eq!(drift_regressed.newly_opened_paths.len(), 1);
    assert!(!drift_regressed.execution_authority);
    let drift_improved = diff_hot_attack_paths(&rep.attack_paths, &rep.attack_paths[..1], 0.14, 0.10);
    assert!(!drift_improved.security_posture_regressed);
    assert_eq!(drift_improved.remediated_paths.len(), 1);
}

#[test]
fn links_that_lead_to_no_crown_jewel_do_not_slow_down_the_path_search() {
    let node = |id: String, kind: &str| OntologySecurityNode {
        name: id.clone(),
        resource_id: id,
        resource_type: kind.into(),
        ..Default::default()
    };
    let edge = |src: String, dst: String| OntologySecurityEdge {
        src_id: src,
        dst_id: dst,
        relation_type: "depends_on".into(),
        inhibitor_key: None,
    };
    // Five layers of 40 services, all linked: 40^5 dead ends from the workload.
    let mut nodes = vec![node("web".into(), "compute.vm"), node("kv".into(), "secret-store")];
    let mut edges = Vec::new();
    for layer in 0..5 {
        for i in 0..40 {
            nodes.push(node(format!("l{layer}-{i}"), "compute.vm"));
            for j in 0..40 {
                let from = if layer == 0 { "web".into() } else { format!("l{}-{j}", layer - 1) };
                edges.push(edge(from, format!("l{layer}-{i}")));
            }
        }
    }
    // The only path has the greatest length, and a longer one is out of reach.
    for (src, dst) in [("web", "p1"), ("p1", "p2"), ("p2", "p3"), ("p3", "p4"), ("p4", "kv"), ("p4", "p5"), ("p5", "kv")] {
        edges.push(edge(src.into(), dst.into()));
    }
    nodes.extend((1..=5).map(|i| node(format!("p{i}"), "compute.vm")));
    let finding = SecurityFindingSignal {
        finding_id: "f1".into(),
        severity: "high".into(),
        deployed_workloads: vec!["web".into()],
        ..Default::default()
    };
    let report = discover_chained_attack_paths(&[finding], &nodes, &edges, 0.14);
    let chains: Vec<_> = report.attack_paths.iter().map(|p| p.node_chain.join(" ")).collect();
    assert_eq!(chains, ["web p1 p2 p3 p4 kv"]);
}
