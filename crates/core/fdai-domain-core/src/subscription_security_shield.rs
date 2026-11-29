//! Pure-Rust, zero-I/O Subscription-Wide Security Attack-Path Reasoning & Alerting Engine.
//!
//! Evaluates an ontology snapshot covering EVERY resource in a customer's Azure subscription
//! (not only FDAI control-plane resources), discovers multi-hop attack chains and toxic
//! combinations, computes minimal Choke Points, and emits deduplicated, HIL-gated,
//! shadow-mode bilingual security alert notifications.

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathFinding, AttackPathSeverity, ChokePointRecommendation,
    SecurityActivitySignal, SecurityAlertNotification, SecurityEdge, SecurityExemption,
    SecurityNode, SecurityNodeKind, SecurityRelation, SubscriptionDefenseAssessment,
    SubscriptionSecuritySnapshot, SUBSCRIPTION_SECURITY_SCHEMA_VERSION,
};
use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use crate::unknown_vuln_discovery::{
    correlate_multilayer_weak_signals, detect_silent_disappearance, evaluate_first_seen_novelty,
    evaluate_security_invariants, simulate_counterfactual_compromise, ActivityFiveTuple,
    CounterfactualBlastResult, InvariantViolationRecord, NoveltyEvaluation, SecurityInvariantDsl,
    SensorHeartbeatObservation, SilentDisappearanceFinding, WeakSignalChainVerdict,
    WeakSignalEvent,
};

pub const ROUTE_ATTACK_PATH_ALERT: &str = "subscription_security_attack_path_alert";
pub const ROUTE_POSTURE_DIGEST_DAILY: &str = "digest_subscription_security_posture_daily";
pub const TRUST_TIER_A2_OPERATIONAL_ALERT: &str = "a2_operational_alert";
pub const TRUST_TIER_A4_DIGEST: &str = "a4_digest";
pub const SHADOW_AUTONOMY_MODE: &str = "shadow";

const MAX_GRAPH_HOPS: usize = 6;
const MAX_TRAVERSED_PATHS: usize = 128;

fn is_traversal_edge(rel: SecurityRelation) -> bool {
    matches!(
        rel,
        SecurityRelation::ExposesToInternet
            | SecurityRelation::ExposesToAzureCloud
            | SecurityRelation::CanRouteTo
            | SecurityRelation::HasIdentity
            | SecurityRelation::HasRoleOn
            | SecurityRelation::CanReadSecret
            | SecurityRelation::CanWriteData
            | SecurityRelation::CanMutateRbac
            | SecurityRelation::CanDeleteOrPurge
            | SecurityRelation::CanDisableGuardrail
            | SecurityRelation::SharesHostWith
    )
}

fn is_untrusted_entry(node: &SecurityNode) -> bool {
    node.is_internet_exposed
        || node.is_azure_cloud_exposed
        || node.public_network_access_enabled
        || matches!(
            node.kind,
            SecurityNodeKind::Internet
                | SecurityNodeKind::PublicEndpoint
                | SecurityNodeKind::RunnerHost
        )
}

fn is_sensitive_target(node: &SecurityNode) -> bool {
    node.is_crown_jewel
        || node.is_evidence_store
        || matches!(
            node.kind,
            SecurityNodeKind::KeyVault
                | SecurityNodeKind::Database
                | SecurityNodeKind::SubscriptionControlPlane
        )
}

fn is_local_auth_sensitive_kind(kind: SecurityNodeKind) -> bool {
    matches!(
        kind,
        SecurityNodeKind::Database
            | SecurityNodeKind::StorageAccount
            | SecurityNodeKind::KeyVault
            | SecurityNodeKind::ContainerRegistry
            | SecurityNodeKind::AiEndpoint
            | SecurityNodeKind::ContainerCluster
    )
}

fn compute_evidence_digest(pairs: &[(&str, &str)]) -> u64 {
    let bytes = canonical_kv_jcs_bytes(pairs);
    canonical_digest_fnv1a64(&bytes)
}

fn dedup_key_for(subscription_id: &str, signature_id: &str, choke_point_id: &str, target_id: &str) -> String {
    let digest = compute_evidence_digest(&[
        ("choke_point", choke_point_id),
        ("signature", signature_id),
        ("subscription", subscription_id),
        ("target", target_id),
    ]);
    format!("ap:{signature_id}:{digest:016x}")
}

fn finding_id_for(signature_id: &str, entry_id: &str, target_id: &str, digest: u64) -> String {
    let short_entry = entry_id.chars().take(16).collect::<String>();
    let short_target = target_id.chars().take(16).collect::<String>();
    format!("{signature_id}-{short_entry}-{short_target}-{digest:08x}")
}

fn is_active_exemption(
    exemptions: &[SecurityExemption],
    signature_id: &str,
    target_node_id: &str,
    observed_at_ms: i64,
) -> bool {
    exemptions.iter().any(|ex| {
        ex.signature_id == signature_id
            && ex.target_node_id == target_node_id
            && ex.expires_at_ms > observed_at_ms
            && !ex.approved_by.trim().is_empty()
    })
}

fn is_in_change_window(snapshot: &SubscriptionSecuritySnapshot, resource_group: &str) -> bool {
    let Some(cw) = &snapshot.active_change_window else {
        return false;
    };
    snapshot.observed_at_ms >= cw.starts_at_ms
        && snapshot.observed_at_ms <= cw.ends_at_ms
        && cw
            .scoped_resource_groups
            .iter()
            .any(|rg| rg.eq_ignore_ascii_case(resource_group))
}

fn default_action_for_signature(signature_id: &str, target_kind: Option<SecurityNodeKind>) -> &'static str {
    match signature_id {
        "AP-01" => "remediate.disable-public-access",
        "AP-02" => match target_kind {
            Some(SecurityNodeKind::KeyVault) => "remediate.enable-purge-protection",
            _ => "remediate.azure-policy-managed",
        },
        "AP-03" | "AP-05" | "AP-11" => "remediate.right-size-role",
        "AP-04" => "remediate.azure-policy-managed",
        "AP-06" => "remediate.restrict-network-access",
        "AP-07" => "remediate.enable-rbac",
        "AP-08" => "remediate.enable-diagnostic-settings",
        "AP-09" => "remediate.set-retention-policy",
        "AP-10" => "remediate.kubernetes-network-policy",
        "AP-12" | "AP-13" | "AP-14" => "tool.file-security-followup",
        _ => "tool.file-security-followup",
    }
}

fn choose_choke_point(
    hop_nodes: &[String],
    hop_relations: &[SecurityRelation],
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> String {
    // Prefer the first concrete non-Internet exposure/identity/network choke point along the path.
    for (idx, rel) in hop_relations.iter().enumerate() {
        if matches!(
            rel,
            SecurityRelation::ExposesToInternet
                | SecurityRelation::ExposesToAzureCloud
                | SecurityRelation::CanMutateRbac
                | SecurityRelation::HasIdentity
        ) {
            if let Some(next_id) = hop_nodes.get(idx + 1) {
                if nodes_by_id
                    .get(next_id.as_str())
                    .is_some_and(|n| n.kind != SecurityNodeKind::Internet)
                {
                    return next_id.clone();
                }
            }
        }
    }
    for nid in hop_nodes {
        if nodes_by_id
            .get(nid.as_str())
            .is_some_and(|n| n.kind != SecurityNodeKind::Internet)
        {
            return nid.clone();
        }
    }
    hop_nodes.first().cloned().unwrap_or_default()
}

struct FindingSpec<'a> {
    signature_id: &'a str,
    severity: AttackPathSeverity,
    confidence_bps: u16,
    is_active_attack_chain: bool,
    is_canary_tripwire: bool,
    hop_node_ids: Vec<String>,
    hop_relations: Vec<SecurityRelation>,
    mitre_techniques: &'a [&'a str],
    blast_radius_score: u16,
    choke_point_node_id: String,
    recommended_action_type: &'a str,
    summary_en: String,
    summary_ko: String,
}

fn build_finding(
    snapshot: &SubscriptionSecuritySnapshot,
    spec: FindingSpec<'_>,
) -> AttackPathFinding {
    let entry_node_id = spec.hop_node_ids.first().cloned().unwrap_or_default();
    let target_crown_jewel_id = spec.hop_node_ids.last().cloned().unwrap_or_default();
    let hops_joined = spec.hop_node_ids.join("->");
    let digest = compute_evidence_digest(&[
        ("choke_point", spec.choke_point_node_id.as_str()),
        ("hops", hops_joined.as_str()),
        ("signature", spec.signature_id),
        ("subscription", snapshot.subscription_id.as_str()),
        ("target", target_crown_jewel_id.as_str()),
    ]);
    AttackPathFinding {
        finding_id: finding_id_for(spec.signature_id, &entry_node_id, &target_crown_jewel_id, digest),
        signature_id: String::from(spec.signature_id),
        severity: spec.severity,
        confidence_bps: spec.confidence_bps,
        is_active_attack_chain: spec.is_active_attack_chain,
        is_canary_tripwire: spec.is_canary_tripwire,
        entry_node_id,
        target_crown_jewel_id,
        hop_node_ids: spec.hop_node_ids,
        hop_relations: spec.hop_relations,
        mitre_techniques: spec.mitre_techniques.iter().map(|s| String::from(*s)).collect(),
        blast_radius_score: spec.blast_radius_score,
        choke_point_node_id: spec.choke_point_node_id,
        recommended_action_type: String::from(spec.recommended_action_type),
        requires_hil_approval: true,
        autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
        summary_en: spec.summary_en,
        summary_ko: spec.summary_ko,
        evidence_digest_fnv1a: digest,
    }
}

fn discover_multi_hop_exposure_paths(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    adjacency: &BTreeMap<&str, Vec<&SecurityEdge>>,
    out: &mut Vec<AttackPathFinding>,
) {
    let mut seen_pair_sigs: BTreeSet<(String, String, String)> = BTreeSet::new();

    for entry in &snapshot.nodes {
        if !is_untrusted_entry(entry) {
            continue;
        }
        // Direct exposed crown jewel (0-hop exposure)
        if is_sensitive_target(entry) && entry.kind != SecurityNodeKind::Internet {
            let key = (
                String::from("AP-01"),
                entry.node_id.clone(),
                entry.node_id.clone(),
            );
            if seen_pair_sigs.insert(key) {
                let exposure_label = if entry.is_azure_cloud_exposed {
                    "AzureCloud service tag"
                } else {
                    "public internet"
                };
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-01",
                        severity: AttackPathSeverity::Critical,
                        confidence_bps: 9600,
                        is_active_attack_chain: false,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![entry.node_id.clone()],
                        hop_relations: vec![if entry.is_azure_cloud_exposed {
                            SecurityRelation::ExposesToAzureCloud
                        } else {
                            SecurityRelation::ExposesToInternet
                        }],
                        mitre_techniques: &["T1190", "T1530"],
                        blast_radius_score: 90,
                        choke_point_node_id: entry.node_id.clone(),
                        recommended_action_type: default_action_for_signature(
                            "AP-01",
                            Some(entry.kind),
                        ),
                        summary_en: format!(
                            "Crown-jewel resource `{}` ({}) is directly exposed to {}.",
                            entry.name, entry.resource_type, exposure_label
                        ),
                        summary_ko: format!(
                            "핵심 자산 `{}`({})이(가) {}에 직접 노출되어 즉시 침투 경로가 열려 있습니다.",
                            entry.name, entry.resource_type, exposure_label
                        ),
                    },
                ));
            }
        }

        // Bounded BFS multi-hop traversal to sensitive crown jewels or RBAC mutation edges
        let mut queue: VecDeque<(Vec<String>, Vec<SecurityRelation>)> = VecDeque::new();
        queue.push_back((vec![entry.node_id.clone()], Vec::new()));

        while let Some((path, rels)) = queue.pop_front() {
            if out.len() >= MAX_TRAVERSED_PATHS {
                return;
            }
            if rels.len() >= MAX_GRAPH_HOPS {
                continue;
            }
            let Some(curr_id) = path.last() else {
                continue;
            };
            let Some(edges) = adjacency.get(curr_id.as_str()) else {
                continue;
            };
            for edge in edges {
                if !is_traversal_edge(edge.relation) {
                    continue;
                }
                if path.iter().any(|visited| visited == &edge.to) {
                    continue;
                }
                let Some(next_node) = nodes_by_id.get(edge.to.as_str()) else {
                    continue;
                };
                let mut next_path = path.clone();
                next_path.push(edge.to.clone());
                let mut next_rels = rels.clone();
                next_rels.push(edge.relation);

                if edge.relation == SecurityRelation::CanMutateRbac {
                    let key = (
                        String::from("AP-03"),
                        entry.node_id.clone(),
                        next_node.node_id.clone(),
                    );
                    if seen_pair_sigs.insert(key) {
                        let choke = choose_choke_point(&next_path, &next_rels, nodes_by_id);
                        out.push(build_finding(
                            snapshot,
                            FindingSpec {
                                signature_id: "AP-03",
                                severity: AttackPathSeverity::Critical,
                                confidence_bps: 9700,
                                is_active_attack_chain: false,
                                is_canary_tripwire: false,
                                hop_node_ids: next_path.clone(),
                                hop_relations: next_rels.clone(),
                                mitre_techniques: &["T1098", "T1078.004"],
                                blast_radius_score: 98,
                                choke_point_node_id: choke,
                                recommended_action_type: default_action_for_signature(
                                    "AP-03",
                                    Some(next_node.kind),
                                ),
                                summary_en: format!(
                                    "Privilege escalation path from `{}` reaches unconstrained RBAC mutation on `{}` ({} hops).",
                                    entry.name,
                                    next_node.name,
                                    next_rels.len()
                                ),
                                summary_ko: format!(
                                    "`{}`에서 시작해 {}홉 만에 `{}`의 RBAC 권한 변경(권한 상승)에 도달할 수 있습니다.",
                                    entry.name,
                                    next_rels.len(),
                                    next_node.name
                                ),
                            },
                        ));
                    }
                    continue;
                }

                if is_sensitive_target(next_node) {
                    let key = (
                        String::from("AP-01"),
                        entry.node_id.clone(),
                        next_node.node_id.clone(),
                    );
                    if seen_pair_sigs.insert(key) {
                        let choke = choose_choke_point(&next_path, &next_rels, nodes_by_id);
                        let blast = (75_u16 + (next_rels.len() as u16).saturating_mul(5)).min(95);
                        out.push(build_finding(
                            snapshot,
                            FindingSpec {
                                signature_id: "AP-01",
                                severity: AttackPathSeverity::Critical,
                                confidence_bps: 9400,
                                is_active_attack_chain: false,
                                is_canary_tripwire: false,
                                hop_node_ids: next_path.clone(),
                                hop_relations: next_rels.clone(),
                                mitre_techniques: &["T1190", "T1552.005", "T1530"],
                                blast_radius_score: blast,
                                choke_point_node_id: choke,
                                recommended_action_type: default_action_for_signature(
                                    "AP-01",
                                    Some(next_node.kind),
                                ),
                                summary_en: format!(
                                    "Multi-hop attack path ({} hops) connects exposed `{}` to crown jewel `{}` ({}).",
                                    next_rels.len(),
                                    entry.name,
                                    next_node.name,
                                    next_node.resource_type
                                ),
                                summary_ko: format!(
                                    "외부/신뢰경계 노출 진입점 `{}`에서 {}홉을 거쳐 핵심 자산 `{}`({})에 도달하는 공격 경로가 추론되었습니다.",
                                    entry.name,
                                    next_rels.len(),
                                    next_node.name,
                                    next_node.resource_type
                                ),
                            },
                        ));
                    }
                    continue;
                }

                queue.push_back((next_path, next_rels));
            }
        }
    }
}

fn evaluate_structural_and_temporal_signatures(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    adjacency: &BTreeMap<&str, Vec<&SecurityEdge>>,
    out: &mut Vec<AttackPathFinding>,
) {
    // AP-02: Wiper / Ransomware protection gaps on Crown Jewels & Key Vaults
    for node in &snapshot.nodes {
        if (node.is_crown_jewel && !node.resource_lock_can_not_delete)
            || (node.kind == SecurityNodeKind::KeyVault && !node.purge_protection_enabled)
        {
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-02",
                    severity: AttackPathSeverity::Critical,
                    confidence_bps: 9800,
                    is_active_attack_chain: false,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![node.node_id.clone()],
                    hop_relations: vec![SecurityRelation::CanDeleteOrPurge],
                    mitre_techniques: &["T1485", "T1490"],
                    blast_radius_score: 95,
                    choke_point_node_id: node.node_id.clone(),
                    recommended_action_type: default_action_for_signature(
                        "AP-02",
                        Some(node.kind),
                    ),
                    summary_en: format!(
                        "Crown jewel `{}` lacks anti-wiper protection (CanNotDelete lock={}, Key Vault purge protection={}).",
                        node.name, node.resource_lock_can_not_delete, node.purge_protection_enabled
                    ),
                    summary_ko: format!(
                        "핵심 자산 `{}`에 삭제/영구파기 방지 보호가 누락되었습니다(CanNotDelete 잠금={}, Purge Protection={}). 랜섬웨어·와이퍼 공격 시 복구 불가 파괴 위험이 있습니다.",
                        node.name, node.resource_lock_can_not_delete, node.purge_protection_enabled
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
                    severity: AttackPathSeverity::Critical,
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

fn evaluate_temporal_signals(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    out: &mut Vec<AttackPathFinding>,
) {
    let mut config_tamper_signals: Vec<&SecurityActivitySignal> = Vec::new();
    let mut exfil_or_abuse_signals: Vec<&SecurityActivitySignal> = Vec::new();

    for sig in &snapshot.activity_signals {
        let target_name = nodes_by_id
            .get(sig.target_node_id.as_str())
            .map_or(sig.target_node_id.as_str(), |n| n.name.as_str());

        match sig.kind {
            ActivitySignalKind::CanaryHoneytokenTouched => {
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-13",
                        severity: AttackPathSeverity::Critical,
                        confidence_bps: 10_000,
                        is_active_attack_chain: true,
                        is_canary_tripwire: true,
                        hop_node_ids: vec![sig.actor_id.clone(), sig.target_node_id.clone()],
                        hop_relations: vec![SecurityRelation::CanReadSecret],
                        mitre_techniques: &["T1552", "T1087"],
                        blast_radius_score: 100,
                        choke_point_node_id: sig.target_node_id.clone(),
                        recommended_action_type: default_action_for_signature("AP-13", None),
                        summary_en: format!(
                            "CONFIRMED INTRUSION TRIPWIRE: Canary honeytoken `{}` was accessed by `{}` ({}).",
                            target_name, sig.actor_id, sig.detail
                        ),
                        summary_ko: format!(
                            "[침해 확정 트립와이어] 카나리 허니토큰 `{}`에 `{}`이(가) 접근했습니다({}). 즉시 계정 격리 및 사고 대응이 필요합니다.",
                            target_name, sig.actor_id, sig.detail
                        ),
                    },
                ));
            }
            ActivitySignalKind::UnsignedImageDeployed => {
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-10",
                        severity: AttackPathSeverity::Critical,
                        confidence_bps: 9600,
                        is_active_attack_chain: true,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![sig.actor_id.clone(), sig.target_node_id.clone()],
                        hop_relations: vec![SecurityRelation::ModifiedBy],
                        mitre_techniques: &["T1525", "T1610"],
                        blast_radius_score: 92,
                        choke_point_node_id: sig.target_node_id.clone(),
                        recommended_action_type: default_action_for_signature("AP-10", None),
                        summary_en: format!(
                            "Unsigned or unattested container image deployed onto `{}` by `{}` ({}).",
                            target_name, sig.actor_id, sig.detail
                        ),
                        summary_ko: format!(
                            "미서명/미검증 컨테이너 이미지가 `{}`에 `{}`에 의해 배포되었습니다({}). 즉시 배포 롤백 및 Admission 서명 강제가 필요합니다.",
                            target_name, sig.actor_id, sig.detail
                        ),
                    },
                ));
            }
            ActivitySignalKind::SuspiciousPromptInjectionAttempt => {
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-14",
                        severity: AttackPathSeverity::High,
                        confidence_bps: 8800,
                        is_active_attack_chain: true,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![sig.actor_id.clone(), sig.target_node_id.clone()],
                        hop_relations: vec![SecurityRelation::CanRouteTo],
                        mitre_techniques: &["AML.T0051", "T1059"],
                        blast_radius_score: 85,
                        choke_point_node_id: sig.target_node_id.clone(),
                        recommended_action_type: default_action_for_signature("AP-14", None),
                        summary_en: format!(
                            "Prompt-injection attempt targeting AI/autonomous endpoint `{}` from `{}` ({}).",
                            target_name, sig.actor_id, sig.detail
                        ),
                        summary_ko: format!(
                            "AI/자율 제어 엔드포인트 `{}`를 겨냥한 프롬프트 인젝션 시도가 `{}`로부터 탐지되었습니다({}). Prompt Shields 차단 및 실행 격리 검토가 필요합니다.",
                            target_name, sig.actor_id, sig.detail
                        ),
                    },
                ));
            }
            ActivitySignalKind::LogQuotaExhausted => {
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-08",
                        severity: AttackPathSeverity::Critical,
                        confidence_bps: 9700,
                        is_active_attack_chain: true,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![sig.actor_id.clone(), sig.target_node_id.clone()],
                        hop_relations: vec![SecurityRelation::CanDisableGuardrail],
                        mitre_techniques: &["T1562.008"],
                        blast_radius_score: 93,
                        choke_point_node_id: sig.target_node_id.clone(),
                        recommended_action_type: default_action_for_signature("AP-08", None),
                        summary_en: format!(
                            "ACTIVE AUDIT BLINDING: Log ingestion quota exhausted on `{}` ({}).",
                            target_name, sig.detail
                        ),
                        summary_ko: format!(
                            "[능동 감사 마비 경보] `{}`의 일일 로그 수집 쿼터가 소진되었습니다({}). 공격 은폐 가능성을 즉시 조사하고 보안 워크스페이스 쿼터를 해제하세요.",
                            target_name, sig.detail
                        ),
                    },
                ));
            }
            ActivitySignalKind::PublicAccessEnabled
            | ActivitySignalKind::ResourceLockDeleted
            | ActivitySignalKind::PolicyAssignmentDeleted
            | ActivitySignalKind::RbacEscalation => {
                config_tamper_signals.push(sig);
            }
            ActivitySignalKind::KeyVaultMassSecretRead
            | ActivitySignalKind::AnomalousOutboundExfiltration => {
                exfil_or_abuse_signals.push(sig);
            }
        }
    }

    // Correlate config-tampering + exfiltration/abuse within correlation_window_ms -> AP-12 Active Attack Chain
    for tamper in &config_tamper_signals {
        let correlated = exfil_or_abuse_signals.iter().find(|abuse| {
            let delta = (abuse.event_time_ms - tamper.event_time_ms).abs();
            delta <= snapshot.correlation_window_ms
                && (abuse.actor_id == tamper.actor_id
                    || abuse.target_node_id == tamper.target_node_id)
        });
        if let Some(abuse) = correlated {
            let target_name = nodes_by_id
                .get(abuse.target_node_id.as_str())
                .map_or(abuse.target_node_id.as_str(), |n| n.name.as_str());
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-12",
                    severity: AttackPathSeverity::Critical,
                    confidence_bps: 9900,
                    is_active_attack_chain: true,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![
                        tamper.actor_id.clone(),
                        tamper.target_node_id.clone(),
                        abuse.target_node_id.clone(),
                    ],
                    hop_relations: vec![SecurityRelation::ModifiedBy, SecurityRelation::CanReadSecret],
                    mitre_techniques: &["T1562", "T1530", "T1041"],
                    blast_radius_score: 99,
                    choke_point_node_id: tamper.target_node_id.clone(),
                    recommended_action_type: default_action_for_signature("AP-12", None),
                    summary_en: format!(
                        "ACTIVE ATTACK CHAIN: Guardrail/config tamper (`{}`) by `{}` correlated within {}ms with `{}` on `{}`.",
                        tamper.detail,
                        tamper.actor_id,
                        (abuse.event_time_ms - tamper.event_time_ms).abs(),
                        abuse.detail,
                        target_name
                    ),
                    summary_ko: format!(
                        "[능동 침해 연쇄 추론] `{}`의 가드레일/설정 변경(`{}`) 직후 {}ms 이내에 `{}`에서 비정상 접근/유출(`{}`)이 연쇄 발생했습니다. 즉시 격리 및 조사하세요.",
                        tamper.actor_id,
                        tamper.detail,
                        (abuse.event_time_ms - tamper.event_time_ms).abs(),
                        target_name,
                        abuse.detail
                    ),
                },
            ));
        } else if tamper.anomaly_score_x100 >= 300 {
            let target_name = nodes_by_id
                .get(tamper.target_node_id.as_str())
                .map_or(tamper.target_node_id.as_str(), |n| n.name.as_str());
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-12",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 8700,
                    is_active_attack_chain: true,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![tamper.actor_id.clone(), tamper.target_node_id.clone()],
                    hop_relations: vec![SecurityRelation::ModifiedBy],
                    mitre_techniques: &["T1562", "T1098"],
                    blast_radius_score: 85,
                    choke_point_node_id: tamper.target_node_id.clone(),
                    recommended_action_type: default_action_for_signature("AP-12", None),
                    summary_en: format!(
                        "High-anomaly security control change on `{}` by `{}` (score={:.2}, {}).",
                        target_name,
                        tamper.actor_id,
                        f64::from(tamper.anomaly_score_x100) / 100.0,
                        tamper.detail
                    ),
                    summary_ko: format!(
                        "`{}`에서 `{}`의 고이상도 보안 통제 변경이 탐지되었습니다(이상도={:.2}, {}).",
                        target_name,
                        tamper.actor_id,
                        f64::from(tamper.anomaly_score_x100) / 100.0,
                        tamper.detail
                    ),
                },
            ));
        }
    }
}

fn compute_choke_points(
    findings: &[AttackPathFinding],
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> Vec<ChokePointRecommendation> {
    let mut stats: BTreeMap<&str, (usize, usize, &str)> = BTreeMap::new();
    for f in findings {
        let entry = stats
            .entry(f.choke_point_node_id.as_str())
            .or_insert((0, 0, f.recommended_action_type.as_str()));
        entry.0 += 1;
        if f.severity == AttackPathSeverity::Critical {
            entry.1 += 1;
        }
    }

    let mut recs: Vec<ChokePointRecommendation> = stats
        .into_iter()
        .map(|(node_id, (total, critical, action_type))| {
            let (name, rg) = nodes_by_id
                .get(node_id)
                .map_or((node_id, "subscription"), |n| {
                    (n.name.as_str(), n.resource_group.as_str())
                });
            ChokePointRecommendation {
                node_id: String::from(node_id),
                resource_name: String::from(name),
                resource_group: String::from(rg),
                paths_severed: total,
                critical_paths_severed: critical,
                recommended_action_type: String::from(action_type),
                rationale_en: format!(
                    "Hardening `{name}` via `{action_type}` severs {total} attack path(s) ({critical} Critical)."
                ),
                rationale_ko: format!(
                    "`{name}`에 `{action_type}` 조치를 적용하면 총 {total}개(치명 {critical}개)의 공격 경로가 동시에 차단됩니다."
                ),
            }
        })
        .collect();

    recs.sort_by(|a, b| {
        b.critical_paths_severed
            .cmp(&a.critical_paths_severed)
            .then_with(|| b.paths_severed.cmp(&a.paths_severed))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    recs
}

fn build_notifications(
    snapshot: &SubscriptionSecuritySnapshot,
    findings: &[AttackPathFinding],
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> Vec<SecurityAlertNotification> {
    let cooldown_ms = i64::try_from(snapshot.alert_cooldown_seconds)
        .unwrap_or(3600)
        .saturating_mul(1000);
    let mut alerts = Vec::with_capacity(findings.len());

    for f in findings {
        let dedup_key = dedup_key_for(
            &snapshot.subscription_id,
            &f.signature_id,
            &f.choke_point_node_id,
            &f.target_crown_jewel_id,
        );
        let bypass_suppression = f.is_canary_tripwire || f.is_active_attack_chain;

        let suppressed_by_exemption = !bypass_suppression
            && is_active_exemption(
                &snapshot.exemptions,
                &f.signature_id,
                &f.target_crown_jewel_id,
                snapshot.observed_at_ms,
            );

        let suppressed_by_cooldown = !bypass_suppression
            && snapshot
                .recent_alert_timestamps_ms
                .get(&dedup_key)
                .is_some_and(|last_ts| snapshot.observed_at_ms.saturating_sub(*last_ts) < cooldown_ms);

        let target_rg = nodes_by_id
            .get(f.target_crown_jewel_id.as_str())
            .map_or("", |n| n.resource_group.as_str());
        let held_by_change_window =
            !bypass_suppression && !target_rg.is_empty() && is_in_change_window(snapshot, target_rg);

        let should_deliver_now =
            !suppressed_by_exemption && !suppressed_by_cooldown && !held_by_change_window;

        let (route_name, trust_tier) = match f.severity {
            AttackPathSeverity::Critical | AttackPathSeverity::High => {
                (ROUTE_ATTACK_PATH_ALERT, TRUST_TIER_A2_OPERATIONAL_ALERT)
            }
            AttackPathSeverity::Medium | AttackPathSeverity::Low => {
                (ROUTE_POSTURE_DIGEST_DAILY, TRUST_TIER_A4_DIGEST)
            }
        };

        let alert_digest = compute_evidence_digest(&[
            ("dedup_key", dedup_key.as_str()),
            ("finding_id", f.finding_id.as_str()),
            ("route", route_name),
        ]);

        let choke_name = nodes_by_id
            .get(f.choke_point_node_id.as_str())
            .map_or(f.choke_point_node_id.as_str(), |n| n.name.as_str());

        let title_en = format!(
            "[FDAI {}][{}] {} — Choke Point: {}",
            f.severity.label(),
            f.signature_id,
            if f.is_canary_tripwire {
                "Canary Tripwire Intrusion"
            } else if f.is_active_attack_chain {
                "Active Attack Chain Detected"
            } else {
                "Subscription Attack Path Detected"
            },
            choke_name
        );
        let title_ko = format!(
            "[FDAI {}][{}] {} — 핵심 차단점: {}",
            f.severity.label(),
            f.signature_id,
            if f.is_canary_tripwire {
                "카나리 트립와이어 침해 확정"
            } else if f.is_active_attack_chain {
                "능동 침해 연쇄 탐지"
            } else {
                "구독 공격 경로 탐지"
            },
            choke_name
        );
        let body_en = format!(
            "{} | Path: {} | Recommended HIL Action (shadow mode): `{}` on `{}` | MITRE: {}",
            f.summary_en,
            f.hop_node_ids.join(" -> "),
            f.recommended_action_type,
            choke_name,
            f.mitre_techniques.join(", ")
        );
        let body_ko = format!(
            "{} | 공격 경로: {} | 권장 승인 조치(Shadow 모드, 자동변경 없음): `{}` (`{}`) | MITRE: {}",
            f.summary_ko,
            f.hop_node_ids.join(" -> "),
            f.recommended_action_type,
            choke_name,
            f.mitre_techniques.join(", ")
        );

        alerts.push(SecurityAlertNotification {
            alert_id: format!("sec-alert-{alert_digest:016x}"),
            route_name: String::from(route_name),
            trust_tier: String::from(trust_tier),
            severity: f.severity,
            dedup_key,
            suppressed_by_cooldown,
            suppressed_by_exemption,
            held_by_change_window,
            should_deliver_now,
            requires_hil_approval: true,
            autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
            title_en,
            title_ko,
            body_en,
            body_ko,
            attack_path_ids: vec![f.finding_id.clone()],
            top_choke_points: vec![f.choke_point_node_id.clone()],
            proposed_action_types: vec![f.recommended_action_type.clone()],
            evidence_digest_fnv1a: f.evidence_digest_fnv1a,
        });
    }

    alerts
}

/// Deterministically evaluate a subscription-wide ontology snapshot and emit attack-path
/// findings, ranked Choke Points, and shadow-mode HIL-gated security alert notifications.
#[must_use]
pub fn evaluate_subscription_defense(
    snapshot: &SubscriptionSecuritySnapshot,
) -> SubscriptionDefenseAssessment {
    // Evidence-governed abstention gate (FDAI Principle 6): never claim a subscription is safe
    // when schema_version is unsupported, inventory is empty, or freshness violates its bound.
    if snapshot.schema_version != SUBSCRIPTION_SECURITY_SCHEMA_VERSION {
        return SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: snapshot.nodes.len(),
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(format!(
                "unsupported_schema_version: received `{}` expected `{}`",
                snapshot.schema_version, SUBSCRIPTION_SECURITY_SCHEMA_VERSION
            )),
        };
    }

    if snapshot.nodes.is_empty() {
        return SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: 0,
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(String::from(
                "incomplete_evidence: subscription ontology snapshot contains zero resources",
            )),
        };
    }

    if snapshot.freshness_seconds > snapshot.max_freshness_seconds {
        return SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: snapshot.nodes.len(),
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(format!(
                "stale_evidence: freshness_seconds={} exceeds max_freshness_seconds={}",
                snapshot.freshness_seconds, snapshot.max_freshness_seconds
            )),
        };
    }

    let nodes_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();
    let mut adjacency: BTreeMap<&str, Vec<&SecurityEdge>> = BTreeMap::new();
    for edge in &snapshot.edges {
        adjacency
            .entry(edge.from.as_str())
            .or_default()
            .push(edge);
    }

    let mut findings = Vec::new();
    discover_multi_hop_exposure_paths(snapshot, &nodes_by_id, &adjacency, &mut findings);
    evaluate_structural_and_temporal_signatures(snapshot, &nodes_by_id, &adjacency, &mut findings);

    // Deterministic ordering: Canary/Active first -> Severity -> Blast Radius -> Finding ID
    findings.sort_by(|a, b| {
        b.is_canary_tripwire
            .cmp(&a.is_canary_tripwire)
            .then_with(|| b.is_active_attack_chain.cmp(&a.is_active_attack_chain))
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| b.blast_radius_score.cmp(&a.blast_radius_score))
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });

    let choke_points = compute_choke_points(&findings, &nodes_by_id);
    let notifications = build_notifications(snapshot, &findings, &nodes_by_id);

    let total_penalty: u32 = findings
        .iter()
        .map(|f| {
            let base = f.severity.base_penalty();
            if f.is_active_attack_chain {
                base.saturating_add(10)
            } else {
                base
            }
        })
        .sum();
    let defense_score_100 = u8::try_from(100_u32.saturating_sub(total_penalty)).unwrap_or(0);
    let posture_grade = if findings
        .iter()
        .any(|f| f.is_canary_tripwire || f.is_active_attack_chain)
    {
        "ACTIVE_THREAT"
    } else if defense_score_100 >= 95 {
        "IRONCLAD"
    } else if defense_score_100 >= 80 {
        "HARDENED"
    } else if defense_score_100 >= 60 {
        "ELEVATED_RISK"
    } else {
        "CRITICAL_EXPOSURE"
    };

    SubscriptionDefenseAssessment {
        schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
        subscription_id: snapshot.subscription_id.clone(),
        observed_at_ms: snapshot.observed_at_ms,
        evaluated_resources: snapshot.nodes.len(),
        evaluated_edges: snapshot.edges.len(),
        evaluated_signals: snapshot.activity_signals.len(),
        attack_paths: findings,
        choke_points,
        notifications,
        defense_score_100,
        posture_grade: String::from(posture_grade),
        stale_evidence_abstained: false,
        abstention_reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::ActiveChangeWindow;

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
}
