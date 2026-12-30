// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified 148-Detector Extended Security Shield Orchestrator (`DET-001`..`DET-148`)
//! & Bitemporal Security Ontology Promotion Bridge (`AP-17`..`AP-30`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityActivitySignal,
};

use super::security_ontology_distiller::BitemporalSecurityEdge;

pub mod domain_a_entra_auth;
pub mod domain_b_app_workload;
pub mod domain_c_ai_foundry;
pub mod domain_d_mcp_agentic;
pub mod domain_e_governance_bypass;
pub mod domain_f_arm_compute;
pub mod domain_g_dataplane_storage;
pub mod domain_h_network_egress;
pub mod domain_i_observability;
pub mod domain_j_aks_supplychain;
pub mod domain_k_multisub_control;
pub mod domain_l_resilience_outage;
pub mod domain_m_paas_blindspots;
pub mod domain_n_autonomy_safety;
pub mod registry;
pub mod types;

pub use registry::{
    all_148_extended_detectors, find_extended_detector_descriptor, ALL_110_EXTENDED_DETECTORS,
    TIER1_38_EXTENDED_DETECTORS,
};
pub use types::{
    ExtendedChangeWindow, ExtendedDetectorDescriptor, ExtendedResourceSnapshot,
    ExtendedRuntimeEvent, ExtendedTelemetryBundle, ExtendedThreatDomain,
    ExtendedThreatEvaluationReport, ExtendedThreatFinding, DETECTORS_PER_DOMAIN,
    EXTENDED_148_DETECTOR_COUNT, EXTENDED_DETECTOR_COUNT, TIER1_DETECTOR_COUNT,
};

fn build_report(
    findings: Vec<ExtendedThreatFinding>,
    detectors_evaluated: usize,
) -> ExtendedThreatEvaluationReport {
    let mut domain_hit_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut blindspots: BTreeSet<String> = BTreeSet::new();
    let (mut critical_count, mut high_count, mut medium_count) = (0usize, 0usize, 0usize);
    for f in &findings {
        *domain_hit_counts.entry(f.domain.code().to_string()).or_insert(0) += 1;
        if f.is_observability_blindspot && !f.target_resource.is_empty() {
            blindspots.insert(f.target_resource.clone());
        }
        match f.severity {
            AttackPathSeverity::Critical => critical_count += 1,
            AttackPathSeverity::High => high_count += 1,
            AttackPathSeverity::Medium | AttackPathSeverity::Low => medium_count += 1,
        }
    }
    ExtendedThreatEvaluationReport {
        findings,
        domain_hit_counts,
        blindspot_targets: blindspots.into_iter().collect(),
        detectors_evaluated,
        critical_count,
        high_count,
        medium_count,
    }
}

#[must_use]
pub fn evaluate_extended_110_threats(
    bundle: &ExtendedTelemetryBundle,
) -> ExtendedThreatEvaluationReport {
    let mut findings = Vec::new();
    findings.extend(domain_a_entra_auth::evaluate_domain_a(bundle));
    findings.extend(domain_b_app_workload::evaluate_domain_b(bundle));
    findings.extend(domain_c_ai_foundry::evaluate_domain_c(bundle));
    findings.extend(domain_d_mcp_agentic::evaluate_domain_d(bundle));
    findings.extend(domain_e_governance_bypass::evaluate_domain_e(bundle));
    findings.extend(domain_f_arm_compute::evaluate_domain_f(bundle));
    findings.extend(domain_g_dataplane_storage::evaluate_domain_g(bundle));
    findings.extend(domain_h_network_egress::evaluate_domain_h(bundle));
    findings.extend(domain_i_observability::evaluate_domain_i(bundle));
    findings.extend(domain_j_aks_supplychain::evaluate_domain_j(bundle));
    build_report(findings, EXTENDED_DETECTOR_COUNT)
}

#[must_use]
pub fn evaluate_extended_148_threats(
    bundle: &ExtendedTelemetryBundle,
) -> ExtendedThreatEvaluationReport {
    let mut findings = evaluate_extended_110_threats(bundle).findings;
    findings.extend(domain_k_multisub_control::evaluate_domain_k(bundle));
    findings.extend(domain_l_resilience_outage::evaluate_domain_l(bundle));
    findings.extend(domain_m_paas_blindspots::evaluate_domain_m(bundle));
    findings.extend(domain_n_autonomy_safety::evaluate_domain_n(bundle));
    build_report(findings, EXTENDED_148_DETECTOR_COUNT)
}

#[must_use]
pub fn promote_extended_findings_to_bitemporal_edges(
    report: &ExtendedThreatEvaluationReport,
    recorded_at_ms: i64,
) -> Vec<BitemporalSecurityEdge> {
    report
        .findings
        .iter()
        .map(|f| {
            let grade = if f.is_observability_blindspot {
                "incomplete_unverified_empty"
            } else {
                "authoritative_control_and_runtime_telemetry"
            };
            let weight = match f.severity {
                AttackPathSeverity::Critical => 1.0,
                AttackPathSeverity::High => 0.85,
                AttackPathSeverity::Medium => 0.65,
                AttackPathSeverity::Low => 0.4,
            };
            BitemporalSecurityEdge {
                from_node_id: format!("actor:{}", f.actor),
                to_node_id: format!("target:{}", f.target_resource),
                relation_type: format!("extended_threat:{}", f.detector_id.to_ascii_lowercase()),
                valid_from_ms: f.observed_from_ms,
                valid_to_ms: f.observed_to_ms,
                recorded_at_ms,
                weight,
                unless_inhibitors: vec![format!("rule:{}", f.rule_id)],
                mechanism_id: format!("mech.extended.{}", f.domain.code()),
                evidence_grade: grade.to_string(),
            }
        })
        .collect()
}

fn domain_to_signal_kind(f: &ExtendedThreatFinding) -> ActivitySignalKind {
    if f.is_observability_blindspot {
        return ActivitySignalKind::LogQuotaExhausted;
    }
    match f.domain {
        ExtendedThreatDomain::DomainAEntraAuth | ExtendedThreatDomain::DomainBAppWorkload => {
            ActivitySignalKind::RbacEscalation
        }
        ExtendedThreatDomain::DomainCAiFoundry | ExtendedThreatDomain::DomainDMcpAgentic => {
            ActivitySignalKind::SuspiciousPromptInjectionAttempt
        }
        ExtendedThreatDomain::DomainEGovernanceBypass => {
            ActivitySignalKind::PolicyAssignmentDeleted
        }
        ExtendedThreatDomain::DomainFArmCompute | ExtendedThreatDomain::DomainGDataplaneStorage => {
            ActivitySignalKind::KeyVaultMassSecretRead
        }
        ExtendedThreatDomain::DomainHNetworkEgress => {
            ActivitySignalKind::AnomalousOutboundExfiltration
        }
        ExtendedThreatDomain::DomainIObservabilityBlinding => ActivitySignalKind::LogQuotaExhausted,
        ExtendedThreatDomain::DomainJAksSupplyChainBilling => {
            ActivitySignalKind::UnsignedImageDeployed
        }
        ExtendedThreatDomain::DomainKMultiSubControl => ActivitySignalKind::RbacEscalation,
        ExtendedThreatDomain::DomainLResilienceOutage => ActivitySignalKind::PolicyAssignmentDeleted,
        ExtendedThreatDomain::DomainMPaasBlindspots => ActivitySignalKind::KeyVaultMassSecretRead,
        ExtendedThreatDomain::DomainNAutonomySafety => {
            ActivitySignalKind::SuspiciousPromptInjectionAttempt
        }
    }
}

fn extended_signal_fnv1a64(parts: &[&str]) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for part in parts {
        for &b in part.as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= 0x1f;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Extracts a canonical extended detector ID (`DET-001`..`DET-148`) from a bridged
/// `SecurityActivitySignal` emitted by `extended_findings_to_activity_signals`.
#[must_use]
pub fn parse_extended_detector_id_from_signal(sig: &SecurityActivitySignal) -> Option<&str> {
    if let Some(rest) = sig.signal_id.strip_prefix("ext-sig-") {
        if let Some(after_det) = rest.strip_prefix("DET-") {
            let digits = after_det
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            if digits >= 3 {
                let candidate = &rest[..4 + digits];
                if find_extended_detector_descriptor(candidate).is_some() {
                    return Some(candidate);
                }
            }
        }
    }
    if let Some(rest) = sig.detail.strip_prefix("[DET-") {
        if let Some(end) = rest.find(']') {
            let candidate = &sig.detail[1..5 + end];
            if find_extended_detector_descriptor(candidate).is_some() {
                return Some(candidate);
            }
        }
    }
    None
}

#[must_use]
pub fn extended_findings_to_activity_signals(
    report: &ExtendedThreatEvaluationReport,
) -> Vec<SecurityActivitySignal> {
    report
        .findings
        .iter()
        .map(|f| {
            let ts_str = f.observed_from_ms.to_string();
            let digest = extended_signal_fnv1a64(&[
                f.detector_id.as_str(),
                f.target_resource.as_str(),
                f.actor.as_str(),
                ts_str.as_str(),
            ]);
            SecurityActivitySignal {
                signal_id: format!(
                    "ext-sig-{}-{}-{digest:016x}",
                    f.detector_id, f.observed_from_ms
                ),
                event_time_ms: f.observed_from_ms,
                actor_id: f.actor.clone(),
                target_node_id: f.target_resource.clone(),
                kind: domain_to_signal_kind(f),
                anomaly_score_x100: match f.severity {
                    AttackPathSeverity::Critical => 950,
                    AttackPathSeverity::High => 820,
                    AttackPathSeverity::Medium => 650,
                    AttackPathSeverity::Low => 450,
                },
                detail: format!("[{}][{}] {}", f.detector_id, f.attack_path_id, f.summary_en),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_110_orchestrator_promotes_edges_and_blindspots() {
        let clean = evaluate_extended_110_threats(&ExtendedTelemetryBundle::default());
        assert_eq!(clean.detectors_evaluated, 110);
        assert!(clean.findings.is_empty());

        let mut attrs = BTreeMap::new();
        attrs.insert("purge_api_called".to_string(), "true".to_string());
        let bundle = ExtendedTelemetryBundle {
            now_ms: 1_760_000_000_000,
            runtime_events: vec![ExtendedRuntimeEvent {
                event_type: "la_retention_or_purge".to_string(),
                actor: "rogue@example.invalid".to_string(),
                target_resource: "la-central-prod".to_string(),
                timestamp_ms: 1_760_000_000_000,
                attributes: attrs,
                ..Default::default()
            }],
            ..Default::default()
        };
        let rep = evaluate_extended_110_threats(&bundle);
        assert_eq!(rep.findings.len(), 1);
        assert_eq!(rep.findings[0].detector_id, "DET-092");
        assert_eq!(rep.blindspot_targets, vec!["la-central-prod".to_string()]);
        let edges = promote_extended_findings_to_bitemporal_edges(&rep, 1_760_000_005_000);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].evidence_grade, "incomplete_unverified_empty");
        let sigs = extended_findings_to_activity_signals(&rep);
        assert_eq!(sigs.len(), 1);
        assert_eq!(sigs[0].kind, ActivitySignalKind::LogQuotaExhausted);
        assert_eq!(parse_extended_detector_id_from_signal(&sigs[0]), Some("DET-092"));
    }

    #[test]
    fn extended_signals_avoid_collision_and_promote_to_exact_ap17_to_ap30_findings() {
        use fdai_contracts::subscription_security::{
            SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
        };
        use crate::subscription_security_shield::evaluate_subscription_defense;

        let now_ms = 1_760_000_000_000_i64;
        let mut sftp_props = BTreeMap::new();
        sftp_props.insert("isSftpEnabled".to_string(), "true".to_string());
        let mut ex_props = BTreeMap::new();
        ex_props.insert("expiresOn".to_string(), "".to_string());
        let mut nsg_props = BTreeMap::new();
        nsg_props.insert("blocks_azure_loadbalancer_probe".to_string(), "true".to_string());
        let mut lag_attrs = BTreeMap::new();
        lag_attrs.insert("recorded_minus_event_ms".to_string(), "2400000".to_string());

        let bundle = ExtendedTelemetryBundle {
            now_ms,
            resource_snapshots: vec![
                ExtendedResourceSnapshot {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/st1".to_string(),
                    resource_type: "microsoft.storage/storageaccounts".to_string(),
                    subscription_id: "sub-1".to_string(),
                    properties: sftp_props.clone(),
                    ..Default::default()
                },
                ExtendedResourceSnapshot {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/st2".to_string(),
                    resource_type: "microsoft.storage/storageaccounts".to_string(),
                    subscription_id: "sub-1".to_string(),
                    properties: sftp_props,
                    ..Default::default()
                },
                ExtendedResourceSnapshot {
                    resource_id: "/subscriptions/sub-1/providers/Microsoft.Authorization/policyExemptions/ex-1".to_string(),
                    resource_type: "microsoft.authorization/policyexemptions".to_string(),
                    subscription_id: "sub-1".to_string(),
                    properties: ex_props,
                    ..Default::default()
                },
                ExtendedResourceSnapshot {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Network/networkSecurityGroups/nsg-1".to_string(),
                    resource_type: "microsoft.network/networksecuritygroups".to_string(),
                    subscription_id: "sub-1".to_string(),
                    properties: nsg_props,
                    ..Default::default()
                },
            ],
            runtime_events: vec![ExtendedRuntimeEvent {
                event_type: "telemetry_ingestion_lag".to_string(),
                actor: "collector".to_string(),
                target_resource: "activity-pipeline".to_string(),
                subscription_id: "sub-1".to_string(),
                timestamp_ms: now_ms,
                attributes: lag_attrs,
                ..Default::default()
            }],
            ..Default::default()
        };

        let rep = evaluate_extended_148_threats(&bundle);
        let sigs = extended_findings_to_activity_signals(&rep);
        assert_eq!(sigs.len(), 5);
        let unique_ids: BTreeSet<&str> = sigs.iter().map(|s| s.signal_id.as_str()).collect();
        assert_eq!(unique_ids.len(), 5, "two DET-138 storage accounts at same now_ms must have distinct signal_ids");

        let mut snap = SubscriptionSecuritySnapshot::new("sub-1", now_ms);
        snap.nodes.push(SecurityNode::hardened_default(
            "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/st1",
            SecurityNodeKind::StorageAccount,
            "microsoft.storage/storageaccounts",
            "rg-1",
            "st1",
        ));
        snap.activity_signals = sigs;
        let assessment = evaluate_subscription_defense(&snap);
        let sig_ids: BTreeSet<&str> = assessment
            .attack_paths
            .iter()
            .map(|p| p.signature_id.as_str())
            .collect();
        for expected in ["AP-27", "AP-28", "AP-29", "AP-30"] {
            assert!(
                sig_ids.contains(expected),
                "expected exact signature {expected} in attack_paths, got {sig_ids:?}"
            );
        }
        assert!(
            !sig_ids.contains("AP-08") && !sig_ids.contains("AP-12") && !sig_ids.contains("AP-14"),
            "extended signals must never be mis-attributed to legacy AP-08/12/14: {sig_ids:?}"
        );
        let ap29_count = assessment
            .attack_paths
            .iter()
            .filter(|p| p.signature_id == "AP-29")
            .count();
        assert_eq!(ap29_count, 2, "both DET-138 storage accounts must produce AP-29 findings");
        assert!(
            assessment.notifications.len() >= 5,
            "every promoted extended AP-27..AP-30 finding must generate a SecurityAlertNotification"
        );
    }
}
