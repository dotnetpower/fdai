// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Structural signature evaluation (AP-02..AP-11) for subscription security shield.

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{
    AttackPathFinding, AttackPathSeverity, SecurityEdge, SecurityNode, SecurityNodeKind,
    SecurityRelation, SubscriptionSecuritySnapshot,
};

use super::temporal_and_alerting::evaluate_temporal_signals;
use crate::unknown_vuln_discovery::{deletion_gap_severity, is_under_attack};
use super::{
    build_finding, default_action_for_signature, is_local_auth_sensitive_kind, FindingSpec,
};

pub(super) fn evaluate_structural_and_temporal_signatures(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    adjacency: &BTreeMap<&str, Vec<&SecurityEdge>>,
    out: &mut Vec<AttackPathFinding>,
) {
    // AP-02: Wiper / Ransomware protection gaps on Crown Jewels & Key Vaults
    for node in &snapshot.nodes {
        let mut gaps_en: Vec<&str> = Vec::new();
        let mut gaps_ko: Vec<&str> = Vec::new();
        if node.is_crown_jewel && !node.resource_lock_can_not_delete {
            gaps_en.push("no CanNotDelete lock");
            gaps_ko.push("삭제 잠금 없음");
        }
        if node.kind == SecurityNodeKind::KeyVault && !node.purge_protection_enabled {
            gaps_en.push("Key Vault purge protection is off");
            gaps_ko.push("Key Vault 영구 삭제 방지 꺼짐");
        }
        // Only the gaps are named: a protection that was not collected counts as on, so the text
        // must not claim that it is.
        if !gaps_en.is_empty() {
            // Hardly anyone locks a disk or a cluster. A missing lock is advice, not an emergency.
            let only_unlocked = gaps_en == ["no CanNotDelete lock"];
            let severity = deletion_gap_severity(snapshot, node, only_unlocked);
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-02",
                    severity,
                    confidence_bps: 9800,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDeleteOrPurge],
                    mitre_techniques: &["T1485", "T1490"],
                    blast_radius_score: match severity {
                        AttackPathSeverity::Critical => 95,
                        AttackPathSeverity::High => 85,
                        _ => 60,
                    },
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-02",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Crown jewel `{}` lacks anti-wiper protection: {}.",
                        node.name,
                        gaps_en.join(", ")
                    ),
                    summary_ko: format!(
                        "핵심 자산 `{}`에 삭제/영구파기 방지 보호가 누락되었습니다({}). 랜섬웨어·와이퍼 공격 시 복구 불가 파괴 위험이 있습니다.",
                        node.name,
                        gaps_ko.join(", ")
                    ),
                },
            ));
        }

        // AP-04: Subscription guardrail blindspots (Defender or Azure Policy disabled)
        if node.kind == SecurityNodeKind::SubscriptionControlPlane
            && (!node.defender_enabled || !node.azure_policy_guardrail_enabled)
        {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-04",
                    // A plan that was never bought is a gap. Someone who removes the guardrails is an attack.
                    severity: if is_under_attack(snapshot, node) { AttackPathSeverity::Critical } else { AttackPathSeverity::High },
                    confidence_bps: 9500,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDisableGuardrail],
                    mitre_techniques: &["T1562.001", "T1578"],
                    blast_radius_score: 92,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-04",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Subscription control plane `{}` has missing preventive/detective guardrails (Azure Policy={}, Defender={}).",
                        node.name, node.azure_policy_guardrail_enabled, node.defender_enabled
                    ),
                    summary_ko: format!(
                        "구독 제어면 `{}`에 예방/탐지 가드레일이 누락되었습니다(Azure Policy={}, Defender={}). IaC 우회 리소스 생성·공용 개방을 제어면에서 막지 못합니다.",
                        node.name, node.azure_policy_guardrail_enabled, node.defender_enabled
                    ),
                },
            ));
        }

        // AP-07: Local auth / static keys enabled on sensitive data/AI/registry planes
        if is_local_auth_sensitive_kind(node.kind) && node.local_auth_enabled {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-07",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 9300,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanReadSecret],
                    mitre_techniques: &["T1552.001", "T1078"],
                    blast_radius_score: 76,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-07",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Resource `{}` ({}) allows static/local authentication instead of Entra ID OAuth/Managed Identity only.",
                        node.name, node.resource_type
                    ),
                    summary_ko: format!(
                        "리소스 `{}`({})에 정적 패스워드/로컬 키 인증이 허용되어 있습니다. Entra Managed Identity 전용 전환이 필요합니다.",
                        node.name, node.resource_type
                    ),
                },
            ));
        }

        // AP-08: Log quota cap audit blinding
        if node.daily_log_quota_capped {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-08",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 9100,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDisableGuardrail],
                    mitre_techniques: &["T1562.008"],
                    blast_radius_score: 78,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-08",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Telemetry store `{}` enforces a daily ingestion cap, allowing log-flooding audit blinding.",
                        node.name
                    ),
                    summary_ko: format!(
                        "감사 로그 저장소 `{}`에 일일 수집 쿼터 상한이 설정되어 있어, 공격자의 로그 플러딩 시 감사 수집이 마비(Audit Blinding)될 위험이 있습니다.",
                        node.name
                    ),
                },
            ));
        }

        // AP-09: Evidence store WORM unlocked
        if node.is_evidence_store && !node.worm_locked {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-09",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 9400,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDeleteOrPurge],
                    mitre_techniques: &["T1070", "T1485"],
                    blast_radius_score: 82,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-09",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Evidence/audit storage `{}` has an unlocked WORM immutability policy (`locked=false`).",
                        node.name
                    ),
                    summary_ko: format!(
                        "증적·감사 스토리지 `{}`의 WORM 불변성 정책이 잠기지 않아(`locked=false`) 권한 탈취 시 감사 흔적 인멸이 가능합니다.",
                        node.name
                    ),
                },
            ));
        }

        // AP-10 (structural): Runner host without Trusted Launch or public AKS cluster
        if node.kind == SecurityNodeKind::RunnerHost && !node.trusted_launch_enabled {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-10",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 9000,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDisableGuardrail],
                    mitre_techniques: &["T1542", "T1195"],
                    blast_radius_score: 80,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: "remediate.azure-policy-managed",
                    summary_en: format!(
                        "Privileged runner host `{}` runs without Trusted Launch (Secure Boot + vTPM).",
                        node.name
                    ),
                    summary_ko: format!(
                        "고권한 배포 러너 호스트 `{}`에 Trusted Launch(Secure Boot + vTPM)가 미적용되어 부트킷/호스트 변조 방어가 취약합니다.",
                        node.name
                    ),
                },
            ));
        }

        // AP-05: Multi-identity co-location on a single compute/runner host
        if matches!(
            node.kind,
            SecurityNodeKind::ComputeWorkload
                | SecurityNodeKind::ContainerCluster
                | SecurityNodeKind::RunnerHost
        ) {
            let bound_identities: Vec<&str> = adjacency
                .get(node.node_id.as_str())
                .map(|edges| {
                    edges
                        .iter()
                        .filter(|e| e.relation == SecurityRelation::HasIdentity)
                        .map(|e| e.to.as_str())
                        .collect()
                })
                .unwrap_or_default();
            if bound_identities.len() >= 2 {
                let mut hops = vec![node.node_id.clone()];
                for id in &bound_identities {
                    hops.push(String::from(*id));
                }
                let rels = vec![SecurityRelation::HasIdentity; bound_identities.len()];
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-05",
                        severity: AttackPathSeverity::High,
                        confidence_bps: 9200,
                        is_active_attack_chain: false,
                        is_canary_tripwire: false,
                        hop_node_ids: hops,
                        hop_relations: rels,
                        mitre_techniques: &["T1552.005", "T1528"],
                        blast_radius_score: 84,
                        choke_point_node_id: node.node_id.clone(),
                        recommended_action_type: default_action_for_signature(
                            "AP-05",
                            Some(node.kind),
                        ),
                        summary_en: format!(
                            "Workload `{}` binds {} Managed Identities concurrently, enabling single-process IMDS cross-domain token theft.",
                            node.name,
                            bound_identities.len()
                        ),
                        summary_ko: format!(
                            "단일 워크로드 `{}`에 {}개의 Managed Identity가 동시 결속되어 있어 SSRF/RCE 1건으로 전 도메인 IMDS 토큰 횡적 탈취가 가능합니다.",
                            node.name,
                            bound_identities.len()
                        ),
                    },
                ));
            }
        }
    }

    // AP-06 & AP-11: Edge-driven egress exfiltration & broad guardrail bypass
    for edge in &snapshot.edges {
        if edge.relation == SecurityRelation::UnrestrictedEgressToInternet {
            let src_name = nodes_by_id
                .get(edge.from.as_str())
                .map_or(edge.from.as_str(), |n| n.name.as_str());
            // Check if this workload also reaches a sensitive resource or identity
            let has_sensitive_link = adjacency.get(edge.from.as_str()).is_some_and(|edges| {
                edges.iter().any(|e| {
                    matches!(
                        e.relation,
                        SecurityRelation::HasIdentity
                            | SecurityRelation::CanReadSecret
                            | SecurityRelation::CanWriteData
                            | SecurityRelation::HasRoleOn
                    )
                })
            });
            if has_sensitive_link {
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-06",
                        severity: AttackPathSeverity::High,
                        confidence_bps: 9000,
                        is_active_attack_chain: false,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![edge.from.clone(), edge.to.clone()],
                        hop_relations: vec![SecurityRelation::UnrestrictedEgressToInternet],
                        mitre_techniques: &["T1041", "T1048"],
                        blast_radius_score: 79,
                        choke_point_node_id: edge.from.clone(),
                        recommended_action_type: default_action_for_signature("AP-06", None),
                        summary_en: format!(
                            "Privileged workload `{}` has unrestricted outbound internet egress without Firewall/FQDN filtering.",
                            src_name
                        ),
                        summary_ko: format!(
                            "민감 권한을 보유한 워크로드 `{}`의 인터넷 아웃바운드가 방화벽/FQDN 허용목록 없이 개방되어 C2 통신 및 데이터 유출 경로가 열려 있습니다.",
                            src_name
                        ),
                    },
                ));
            }
        } else if edge.relation == SecurityRelation::CanDisableGuardrail {
            let target_unprotected = nodes_by_id
                .get(edge.to.as_str())
                .is_some_and(|n| !n.azure_policy_guardrail_enabled);
            if target_unprotected {
                let src_name = nodes_by_id
                    .get(edge.from.as_str())
                    .map_or(edge.from.as_str(), |n| n.name.as_str());
                let dst_name = nodes_by_id
                    .get(edge.to.as_str())
                    .map_or(edge.to.as_str(), |n| n.name.as_str());
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-11",
                        severity: AttackPathSeverity::High,
                        confidence_bps: 8900,
                        is_active_attack_chain: false,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![edge.from.clone(), edge.to.clone()],
                        hop_relations: vec![SecurityRelation::CanDisableGuardrail],
                        mitre_techniques: &["T1562.007", "T1098"],
                        blast_radius_score: 81,
                        choke_point_node_id: edge.from.clone(),
                        recommended_action_type: default_action_for_signature("AP-11", None),
                        summary_en: format!(
                            "Broad write permission on `{}` can weaken guardrails on `{}` without an enforcing Azure Policy Deny boundary.",
                            src_name, dst_name
                        ),
                        summary_ko: format!(
                            "`{}`의 광역 쓰기 권한이 Azure Policy Deny 가드레일 없이 `{}`의 보안 설정을 우회·약화시킬 수 있습니다.",
                            src_name, dst_name
                        ),
                    },
                ));
            }
        }
    }

    // Temporal & Active Intrusion Signals (AP-12, AP-13, AP-14, AP-10 runtime)
    evaluate_temporal_signals(snapshot, nodes_by_id, out);
}

