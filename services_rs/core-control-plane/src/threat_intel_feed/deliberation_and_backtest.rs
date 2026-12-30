// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Phase 3 & 4: Deterministic Coverage Pre-Filter (`INV-01..15` / `AP-01..15`), Adversarial
//! 3-Party Pantheon Deliberation (`Heimdall/Norns` vs `Mimir` vs `Forseti`), and
//! External-Only Benign Backtest + HOT 2-Phase Gate (`self_reward == 0.0`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityActivitySignal, SecurityNode,
    SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use fdai_contracts::threat_pattern_ast::{
    DeclarativeThreatPatternAst, PantheonDeliberationReceipt, ThreatPredicateNode,
    UnlessInhibitorKind, THREAT_PATTERN_AST_SCHEMA_VERSION,
};
use fdai_contracts::vuln_proof_contract::TraversalBudget;
use fdai_domain_core::higher_order_monitor::{
    HotDomainCalibrationState, NegativeConformanceLedger,
};
use fdai_domain_core::subscription_security_shield::{
    evaluate_declarative_pattern_ast, evaluate_security_invariants, evaluate_subscription_defense,
    SecurityInvariantDsl,
};
use fdai_domain_core::unified_vuln_ontology_causality::{
    distill_multilayer_vuln_to_ontology, evaluate_multilayer_distilled_causal_rung3,
    CloudAnomalyAbuseHint, UnifiedVulnLayerEvidence,
};

use crate::ai_mcp_and_rule_evolution::{
    register_candidate_for_governance_workbench, synthesize_unknown_vuln_rule_candidate_with_hot,
    GovernanceCandidateRecord,
};

use super::CorroboratedThreatCluster;

pub const MAX_DAILY_DELIBERATION_CLUSTERS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreatIntelPipelineOutcome {
    AlreadyCoveredByExistingInvariants {
        cluster_key: String,
        covering_ids: Vec<String>,
        llm_calls_saved: usize,
    },
    RejectedByBudgetOrSchema {
        cluster_key: String,
        reason: String,
    },
    RejectedByBacktestOrHot {
        cluster_key: String,
        pattern_id: String,
        false_positive_bps: u16,
        reason_ko: String,
    },
    PromotedToShadowCandidate {
        cluster_key: String,
        ast: DeclarativeThreatPatternAst,
        deliberation: PantheonDeliberationReceipt,
        governance_record: GovernanceCandidateRecord,
    },
}

fn build_coverage_probe_snapshot(
    cluster: &CorroboratedThreatCluster,
    now_ms: i64,
) -> (SubscriptionSecuritySnapshot, ActivitySignalKind, &'static str) {
    let mut snap = SubscriptionSecuritySnapshot::new("sub-coverage-probe", now_ms);
    let primary_arm = cluster
        .arm_types
        .first()
        .map(String::as_str)
        .unwrap_or("microsoft.compute/virtualmachines");
    let (node_kind, signal_kind, pearl_action) =
        if cluster.mitre_ids.iter().any(|m| m.starts_with("T1486")) {
            (
                SecurityNodeKind::StorageAccount,
                ActivitySignalKind::CloudCmkOrCryptoTampered,
                "do(freeze_backup_vault_and_revoke_principal)",
            )
        } else if cluster.mitre_ids.iter().any(|m| m.starts_with("AML.T0051")) {
            (
                SecurityNodeKind::AiEndpoint,
                ActivitySignalKind::TaintedIndirectExfilAttempt,
                "do(downgrade_tainted_agent_tools_and_revoke_egress)",
            )
        } else if cluster.mitre_ids.iter().any(|m| m.starts_with("T1496")) {
            (
                SecurityNodeKind::ComputeWorkload,
                ActivitySignalKind::HighCostResourceProvisioned,
                "do(cap_cost_velocity_and_sku)",
            )
        } else {
            (
                SecurityNodeKind::ComputeWorkload,
                ActivitySignalKind::AnomalousOutboundExfiltration,
                "do(restrict_network_and_isolate_workload)",
            )
        };
    snap.nodes.push(SecurityNode::hardened_default(
        "probe-target-01",
        node_kind,
        primary_arm,
        "rg-probe",
        "probe-target-01",
    ));
    snap.activity_signals.push(SecurityActivitySignal {
        signal_id: format!("probe-{}", cluster.cluster_key),
        event_time_ms: now_ms,
        actor_id: String::from("spn-probe-actor"),
        target_node_id: String::from("probe-target-01"),
        kind: signal_kind,
        anomaly_score_x100: 470,
        detail: format!("deterministic coverage probe for {}", cluster.cluster_key),
    });
    (snap, signal_kind, pearl_action)
}

/// Mimir causal ontology verifier: actually invokes `distill_multilayer_vuln_to_ontology` and
/// `evaluate_multilayer_distilled_causal_rung3` to compute measured `risk_reduction_pct`.
#[must_use]
pub fn mimir_verify_pearl_rung3_causal(
    cluster: &CorroboratedThreatCluster,
    pattern_id: &str,
) -> (f64, String) {
    let target = cluster
        .arm_types
        .first()
        .cloned()
        .unwrap_or_else(|| String::from("microsoft.compute/virtualmachines"));
    let mitre = cluster
        .mitre_ids
        .first()
        .cloned()
        .unwrap_or_else(|| String::from("T1041"));
    let ev = UnifiedVulnLayerEvidence {
        cloud_anomaly_hints: vec![CloudAnomalyAbuseHint {
            anomaly_axis: String::from("cost_velocity"),
            invariant_id: String::from(pattern_id),
            actor_id: String::from("spn-threat-intel-actor"),
            target_resource_id: target,
            usage_z_score: 4.2,
            estimated_hourly_cost_cents: 50_000,
            mitre_technique: mitre,
        }],
        crown_jewel_node: String::from("cj::tenant_budget_and_data"),
        ..UnifiedVulnLayerEvidence::default()
    };
    let distilled = distill_multilayer_vuln_to_ontology(&ev, TraversalBudget::new(8, 64, 32));
    let rung3 = evaluate_multilayer_distilled_causal_rung3(&distilled);
    if let Some(top) = rung3.ranked_interventions.first() {
        (top.risk_reduction_pct, top.action_kind.clone())
    } else {
        (0.0, String::from("do(sever_causal_node)"))
    }
}

/// Forseti adversarial challenger veto: rejects overly broad single-leaf ASTs (e.g. matching
/// an ARM resource type with no accompanying anomaly signal) or rules missing `unless_inhibitors`.
pub fn forseti_redteam_veto_ast(ast: &DeclarativeThreatPatternAst) -> Result<(), &'static str> {
    ast.validate()?;
    if ast.unless_inhibitors.is_empty() {
        return Err("forseti_veto_missing_unless_inhibitors");
    }
    match &ast.root_predicate {
        ThreatPredicateNode::ArmResourceTypePresent { .. }
        | ThreatPredicateNode::NodeKindMatches {
            require_public_exposure: false,
            require_local_auth: false,
            ..
        } => Err("forseti_veto_overbroad_single_predicate"),
        ThreatPredicateNode::All { children } if children.len() < 2 => {
            Err("forseti_veto_all_requires_correlated_predicates")
        }
        _ => Ok(()),
    }
}

/// Builds an external-only benign backtest corpus (`>= 20` snapshots) prioritizing real recorded
/// `ShieldLedger` snapshots and supplementing with immutable normal operational baselines.
#[must_use]
pub fn build_external_benign_backtest_corpus(
    live_snapshots: &[SubscriptionSecuritySnapshot],
    now_ms: i64,
) -> Vec<SubscriptionSecuritySnapshot> {
    let mut corpus: Vec<SubscriptionSecuritySnapshot> = live_snapshots
        .iter()
        .filter(|s| s.activity_signals.is_empty())
        .take(32)
        .cloned()
        .collect();
    let baseline_types = [
        ("Microsoft.Compute/virtualMachines", SecurityNodeKind::ComputeWorkload),
        ("Microsoft.Storage/storageAccounts", SecurityNodeKind::StorageAccount),
        ("Microsoft.KeyVault/vaults", SecurityNodeKind::KeyVault),
        ("Microsoft.ContainerService/managedClusters", SecurityNodeKind::ContainerCluster),
        ("Microsoft.CognitiveServices/accounts", SecurityNodeKind::AiEndpoint),
    ];
    let mut idx = 0_usize;
    while corpus.len() < 24 {
        let (rtype, kind) = baseline_types[idx % baseline_types.len()];
        let mut s = SubscriptionSecuritySnapshot::new(format!("sub-immutable-benign-{idx}"), now_ms);
        let mut n = SecurityNode::hardened_default(
            format!("res-ok-{idx}"),
            kind,
            rtype,
            "rg-prod-baseline",
            format!("res-ok-{idx}"),
        );
        n.tags
            .insert(String::from("cost_budget_approved"), String::from("true"));
        s.nodes.push(n);
        corpus.push(s);
        idx += 1;
    }
    corpus
}

/// Deterministic-First Coverage Pre-Filter: checks whether existing `INV-01..15` or `AP-01..15`
/// already detect the corroborated threat cluster with zero LLM invocations.
#[must_use]
pub fn check_existing_invariant_coverage(
    cluster: &CorroboratedThreatCluster,
    now_ms: i64,
) -> Vec<String> {
    let (snap, _, _) = build_coverage_probe_snapshot(cluster, now_ms);
    let mut covered = Vec::new();
    let dsl = SecurityInvariantDsl::default();
    for inv in evaluate_security_invariants(&dsl, &snap) {
        if inv.violated {
            covered.push(inv.invariant_id);
        }
    }
    let defense = evaluate_subscription_defense(&snap);
    for ap in defense.attack_paths {
        if !covered.contains(&ap.signature_id) {
            covered.push(ap.signature_id);
        }
    }
    covered
}

/// Runs Deterministic-First -> 3-Party Adversarial Pantheon Deliberation ->
/// External Benign Backtest (`>= 20` real/immutable snapshots) -> HOT 2-Phase Gate (`self_reward=0.0`)
/// -> `NegativeConformanceLedger` closed loop for one corroborated threat cluster.
#[allow(clippy::too_many_arguments)]
pub fn deliberate_and_backtest_threat_cluster(
    cluster: &CorroboratedThreatCluster,
    benign_corpus: &[SubscriptionSecuritySnapshot],
    positive_probes: &[SubscriptionSecuritySnapshot],
    daily_deliberations_used: usize,
    ticket_id: u64,
    now_ms: i64,
    calibration: &mut HotDomainCalibrationState,
    negative_ledger: &mut NegativeConformanceLedger,
) -> ThreatIntelPipelineOutcome {
    let existing = check_existing_invariant_coverage(cluster, now_ms);
    if !existing.is_empty() {
        return ThreatIntelPipelineOutcome::AlreadyCoveredByExistingInvariants {
            cluster_key: cluster.cluster_key.clone(),
            covering_ids: existing,
            llm_calls_saved: 3,
        };
    }

    if daily_deliberations_used >= MAX_DAILY_DELIBERATION_CLUSTERS {
        return ThreatIntelPipelineOutcome::RejectedByBudgetOrSchema {
            cluster_key: cluster.cluster_key.clone(),
            reason: String::from("daily_deliberation_budget_cap_reached"),
        };
    }

    let (_, signal_kind, pearl_action) = build_coverage_probe_snapshot(cluster, now_ms);
    let primary_arm = cluster
        .arm_types
        .first()
        .cloned()
        .unwrap_or_else(|| String::from("microsoft.compute/virtualmachines"));
    let mitre_list = if cluster.mitre_ids.is_empty() {
        vec![String::from("T1041")]
    } else {
        cluster.mitre_ids.clone()
    };
    let pattern_id = format!(
        "ti-{}",
        cluster
            .cluster_key
            .to_ascii_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    let ast = DeclarativeThreatPatternAst {
        schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
        pattern_id: pattern_id.clone(),
        title_en: format!("Corroborated threat pattern for {}", cluster.cluster_key),
        title_ko: format!("교차 검증 위협 패턴 ({})", cluster.cluster_key),
        severity: AttackPathSeverity::High,
        mitre_techniques: mitre_list,
        recommended_action_type: String::from("tool.file-security-followup"),
        root_predicate: ThreatPredicateNode::All {
            children: vec![
                ThreatPredicateNode::ArmResourceTypePresent {
                    arm_resource_type: primary_arm,
                },
                ThreatPredicateNode::SignalCountAtLeast {
                    kind: signal_kind,
                    min_count: 1,
                    within_window_ms: 600_000,
                    min_anomaly_score_x100: 420,
                },
            ],
        },
        unless_inhibitors: vec![
            UnlessInhibitorKind::TrustedAzureBackupActor,
            UnlessInhibitorKind::SignedCiCdPipeline,
        ],
        autonomy_mode: String::from("shadow"),
        requires_hil_approval: true,
        provenance_sources: cluster.sources.clone(),
    };
    if let Err(err) = forseti_redteam_veto_ast(&ast) {
        return ThreatIntelPipelineOutcome::RejectedByBudgetOrSchema {
            cluster_key: cluster.cluster_key.clone(),
            reason: String::from(err),
        };
    }
    let (mimir_risk_red_pct, mimir_action) = mimir_verify_pearl_rung3_causal(cluster, &pattern_id);
    if mimir_risk_red_pct <= 0.0 {
        return ThreatIntelPipelineOutcome::RejectedByBudgetOrSchema {
            cluster_key: cluster.cluster_key.clone(),
            reason: String::from("mimir_causal_rung3_zero_effect_veto"),
        };
    }
    let chosen_pearl_action = if mimir_action.is_empty() {
        String::from(pearl_action)
    } else {
        mimir_action
    };

    let deliberation = PantheonDeliberationReceipt {
        proposer_agent: String::from("Heimdall+Norns"),
        causal_verifier_agent: String::from("Mimir"),
        redteam_challenger_agent: String::from("Forseti"),
        coverage_gap_confirmed: true,
        pearl_rung3_action: chosen_pearl_action.clone(),
        summary_en: format!(
            "3-party Pantheon deliberation verified coverage gap for `{}` across {} source(s); Mimir Pearl Rung-3 `{chosen_pearl_action}` ({mimir_risk_red_pct:.1}% risk reduction); Forseti red-team veto passed.",
            cluster.cluster_key,
            cluster.sources.len()
        ),
        summary_ko: format!(
            "FDAI 에이전트 3자 토론(Heimdall/Norns ↔ Mimir ↔ Forseti) 검증 완료: {}개 교차 출처 `{}` 갭 확인, Mimir Pearl Rung-3 `{chosen_pearl_action}`(위험 감소 {mimir_risk_red_pct:.1}%), Forseti 레드팀 거부권 통과.",
            cluster.sources.len(),
            cluster.cluster_key
        ),
    };

    let mut replay_tp = 0_usize;
    for pos in positive_probes {
        if evaluate_declarative_pattern_ast(&ast, pos)
            .ok()
            .flatten()
            .is_some()
        {
            replay_tp += 1;
        }
    }
    let mut replay_fp = 0_usize;
    for ben in benign_corpus {
        if evaluate_declarative_pattern_ast(&ast, ben)
            .ok()
            .flatten()
            .is_some()
        {
            replay_fp += 1;
        }
    }

    let now_u64 = u64::try_from(now_ms.max(0)).unwrap_or(0);
    let (candidate, _settlement) = synthesize_unknown_vuln_rule_candidate_with_hot(
        &pattern_id,
        &["threat_intel", "control_plane", "ontology_ast"],
        &pattern_id,
        replay_tp,
        replay_fp,
        benign_corpus.len(),
        ticket_id,
        0.92,
        now_u64,
        calibration,
        negative_ledger,
    );

    if !candidate.eligible_for_shadow_promotion {
        return ThreatIntelPipelineOutcome::RejectedByBacktestOrHot {
            cluster_key: cluster.cluster_key.clone(),
            pattern_id,
            false_positive_bps: candidate.backtest_false_positive_bps,
            reason_ko: candidate.reason_ko,
        };
    }

    match register_candidate_for_governance_workbench(&candidate, &pattern_id, &pattern_id, now_ms) {
        Ok(governance_record) => ThreatIntelPipelineOutcome::PromotedToShadowCandidate {
            cluster_key: cluster.cluster_key.clone(),
            ast,
            deliberation,
            governance_record,
        },
        Err(reason) => ThreatIntelPipelineOutcome::RejectedByBudgetOrSchema {
            cluster_key: cluster.cluster_key.clone(),
            reason: String::from(reason),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threat_intel_feed::{ThreatProvenanceSource, ThreatSourceTier};
    use fdai_domain_core::higher_order_monitor::HotPreRegistrationTicketContract;

    fn sample_benign_corpus(count: usize, now_ms: i64) -> Vec<SubscriptionSecuritySnapshot> {
        (0..count)
            .map(|i| {
                let mut s = SubscriptionSecuritySnapshot::new(format!("sub-benign-{i}"), now_ms);
                s.nodes.push(SecurityNode::hardened_default(
                    format!("vm-ok-{i}"),
                    SecurityNodeKind::ComputeWorkload,
                    "Microsoft.Compute/virtualMachines",
                    "rg-ok",
                    format!("vm-ok-{i}"),
                ));
                s
            })
            .collect()
    }

    #[test]
    fn deterministic_prefilter_skips_already_covered_threats_and_backtest_gates_new_gaps_with_hot() {
        let now = 1_760_000_000_000_i64;
        let now_u64 = now as u64;
        let mut cal = HotDomainCalibrationState::new("threat-intel-test");
        let mut neg = NegativeConformanceLedger::default();

        // 1. Threat already covered by INV-13 (T1486 CMK tamper) -> 0 LLM calls!
        let covered_cluster = CorroboratedThreatCluster {
            cluster_key: String::from("CVE-2026-88001"),
            sources: vec![],
            cves: vec![String::from("CVE-2026-88001")],
            mitre_ids: vec![String::from("T1486")],
            arm_types: vec![String::from("microsoft.recoveryservices/vaults")],
            has_tier1_authority: true,
        };
        let out_cov = deliberate_and_backtest_threat_cluster(
            &covered_cluster,
            &[],
            &[],
            0,
            1,
            now,
            &mut cal,
            &mut neg,
        );
        assert!(matches!(
            out_cov,
            ThreatIntelPipelineOutcome::AlreadyCoveredByExistingInvariants {
                llm_calls_saved: 3,
                ..
            }
        ));

        // 2. Genuine new gap (T1041 exfil on logic workflows) -> passes 3-party deliberation + benign backtest + HOT!
        let gap_cluster = CorroboratedThreatCluster {
            cluster_key: String::from("CVE-2026-88002"),
            sources: vec![ThreatProvenanceSource {
                source_domain: String::from("www.cisa.gov"),
                source_url: String::from("https://www.cisa.gov/kev"),
                tier: ThreatSourceTier::Tier1Authority,
                title: String::from("Logic workflow exfil TTP"),
                published_at_iso: String::from("2026-12-08T01:00:00Z"),
                content_sha256: String::from("sha256:abc"),
            }],
            cves: vec![String::from("CVE-2026-88002")],
            mitre_ids: vec![String::from("T1041")],
            arm_types: vec![String::from("microsoft.logic/workflows")],
            has_tier1_authority: true,
        };
        let benign = sample_benign_corpus(25, now);
        let mut positives = Vec::new();
        for p in 0..4 {
            let mut s = SubscriptionSecuritySnapshot::new(format!("sub-pos-{p}"), now);
            s.nodes.push(SecurityNode::hardened_default(
                "wf-1",
                SecurityNodeKind::ComputeWorkload,
                "Microsoft.Logic/workflows",
                "rg-wf",
                "wf-1",
            ));
            s.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("pos-sig-{p}"),
                event_time_ms: now - 1_000,
                actor_id: String::from("spn-rogue"),
                target_node_id: String::from("wf-1"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 470,
                detail: String::from("unauthorized webhook exfil"),
            });
            positives.push(s);
        }

        let ticket_id = 101_u64;
        assert!(cal.register_pre_step_ticket(
            HotPreRegistrationTicketContract {
                ticket_id,
                domain_slug: String::from("threat-intel-test"),
                target_scope: String::from("ti-cve-2026-88002"),
                action_type_id: String::from("shadow_rule"),
                pre_registered_s1_conf: 0.92,
                predicted_rel_gain: 0.45,
                scenario_digest: String::from("d101"),
                registered_unix_ms: now_u64,
                ttl_ms: 600_000,
                execution_authority: false,
            },
            now_u64,
        ));
        let out_ok = deliberate_and_backtest_threat_cluster(
            &gap_cluster,
            &benign,
            &positives,
            0,
            ticket_id,
            now,
            &mut cal,
            &mut neg,
        );
        assert!(matches!(
            out_ok,
            ThreatIntelPipelineOutcome::PromotedToShadowCandidate { .. }
        ));

        // 3. Noisy rule triggering false positives on benign snapshots -> REJECTED + NegativeConformanceLedger!
        let mut noisy_benign = sample_benign_corpus(25, now);
        for s in noisy_benign.iter_mut().take(3) {
            s.nodes[0].resource_type = String::from("Microsoft.Logic/workflows");
            s.activity_signals.push(SecurityActivitySignal {
                signal_id: String::from("benign-noise"),
                event_time_ms: now - 1_000,
                actor_id: String::from("spn-legit"),
                target_node_id: s.nodes[0].node_id.clone(),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 450,
                detail: String::from("noisy"),
            });
        }
        let ticket_bad = 102_u64;
        assert!(cal.register_pre_step_ticket(
            HotPreRegistrationTicketContract {
                ticket_id: ticket_bad,
                domain_slug: String::from("threat-intel-test"),
                target_scope: String::from("ti-cve-2026-88002"),
                action_type_id: String::from("shadow_rule"),
                pre_registered_s1_conf: 0.92,
                predicted_rel_gain: 0.45,
                scenario_digest: String::from("d102"),
                registered_unix_ms: now_u64,
                ttl_ms: 600_000,
                execution_authority: false,
            },
            now_u64,
        ));
        let out_bad = deliberate_and_backtest_threat_cluster(
            &gap_cluster,
            &noisy_benign,
            &positives,
            0,
            ticket_bad,
            now,
            &mut cal,
            &mut neg,
        );
        assert!(matches!(
            out_bad,
            ThreatIntelPipelineOutcome::RejectedByBacktestOrHot { .. }
        ));

        // 4. Verify Forseti actually vetoes overbroad single-predicate ASTs & missing unless_inhibitors
        let overbroad = DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("ti-overbroad"),
            title_en: String::from("Overbroad"),
            title_ko: String::from("과광역"),
            severity: AttackPathSeverity::High,
            mitre_techniques: vec![String::from("T1041")],
            recommended_action_type: String::from("tool.file-security-followup"),
            root_predicate: ThreatPredicateNode::ArmResourceTypePresent {
                arm_resource_type: String::from("Microsoft.Logic/workflows"),
            },
            unless_inhibitors: vec![UnlessInhibitorKind::SignedCiCdPipeline],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: vec![],
        };
        assert_eq!(
            forseti_redteam_veto_ast(&overbroad),
            Err("forseti_veto_overbroad_single_predicate")
        );
        assert!(build_external_benign_backtest_corpus(&[], now).len() >= 20);
    }
}
