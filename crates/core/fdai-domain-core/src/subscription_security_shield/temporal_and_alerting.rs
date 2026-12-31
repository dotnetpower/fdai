// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Temporal activity signals (AP-10/12/13/14), Choke Point ranking, and HIL alerting.

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathFinding, AttackPathSeverity, ChokePointRecommendation,
    SecurityActivitySignal, SecurityAlertNotification, SecurityNode, SecurityRelation,
    SubscriptionSecuritySnapshot,
};

use crate::alert_words::{gap_of, is_azure_address, marked, path_words, words, AlertWords, Told};
use super::{
    build_finding, compute_evidence_digest, dedup_key_for, default_action_for_signature,
    is_active_exemption, is_in_change_window, FindingSpec, ROUTE_ATTACK_PATH_ALERT,
    ROUTE_POSTURE_DIGEST_DAILY, SHADOW_AUTONOMY_MODE, TRUST_TIER_A2_OPERATIONAL_ALERT,
    TRUST_TIER_A4_DIGEST,
};

pub(super) fn evaluate_temporal_signals(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    out: &mut Vec<AttackPathFinding>,
) {
    let mut config_tamper_signals: Vec<&SecurityActivitySignal> = Vec::new();
    let mut exfil_or_abuse_signals: Vec<&SecurityActivitySignal> = Vec::new();
    let mut ai_provision_signals: Vec<&SecurityActivitySignal> = Vec::new();
    let mut ai_usage_spike_signals: Vec<&SecurityActivitySignal> = Vec::new();

    for sig in &snapshot.activity_signals {
        let target_node = nodes_by_id.get(sig.target_node_id.as_str()).copied();
        let target_name = target_node.map_or(sig.target_node_id.as_str(), |n| n.name.as_str());

        if let Some(det_id) = super::extended_threats::parse_extended_detector_id_from_signal(sig) {
            if let Some(desc) = super::extended_threats::find_extended_detector_descriptor(det_id) {
                let severity = if sig.anomaly_score_x100 >= 900 {
                    AttackPathSeverity::Critical
                } else if sig.anomaly_score_x100 >= 750 {
                    AttackPathSeverity::High
                } else if sig.anomaly_score_x100 >= 600 {
                    AttackPathSeverity::Medium
                } else {
                    AttackPathSeverity::Low
                };
                let (confidence_bps, blast_radius_score) = match severity {
                    AttackPathSeverity::Critical => (9600, 95),
                    AttackPathSeverity::High => (9000, 84),
                    AttackPathSeverity::Medium => (8200, 68),
                    AttackPathSeverity::Low => (7500, 45),
                };
                let hop_rel = match sig.kind {
                    ActivitySignalKind::LogQuotaExhausted
                    | ActivitySignalKind::PolicyAssignmentDeleted => {
                        SecurityRelation::CanDisableGuardrail
                    }
                    ActivitySignalKind::RbacEscalation => SecurityRelation::CanMutateRbac,
                    ActivitySignalKind::KeyVaultMassSecretRead
                    | ActivitySignalKind::AnomalousOutboundExfiltration => {
                        SecurityRelation::CanReadSecret
                    }
                    ActivitySignalKind::SuspiciousPromptInjectionAttempt => {
                        SecurityRelation::CanRouteTo
                    }
                    _ => SecurityRelation::ModifiedBy,
                };
                let is_active = matches!(
                    severity,
                    AttackPathSeverity::Critical | AttackPathSeverity::High
                ) || sig.kind == ActivitySignalKind::LogQuotaExhausted;
                let mitre = [desc.mitre];
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: desc.attack_path_id,
                        severity,
                        confidence_bps,
                        is_active_attack_chain: is_active,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![sig.actor_id.clone(), sig.target_node_id.clone()],
                        hop_relations: vec![hop_rel],
                        mitre_techniques: &mitre,
                        blast_radius_score,
                        choke_point_node_id: sig.target_node_id.clone(),
                        recommended_action_type: default_action_for_signature(
                            desc.attack_path_id,
                            target_node.map(|n| n.kind),
                        ),
                        summary_en: format!(
                            "[{}][{}] {}: {} (target `{}`, actor `{}`).",
                            desc.id,
                            desc.attack_path_id,
                            desc.title_en,
                            sig.detail,
                            target_name,
                            sig.actor_id
                        ),
                        summary_ko: format!(
                            "[{}][{}] {} — 대상 `{}` · 행위자 `{}` ({}).",
                            desc.id,
                            desc.attack_path_id,
                            desc.title_ko,
                            target_name,
                            sig.actor_id,
                            sig.detail
                        ),
                    },
                ));
                continue;
            }
        }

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
            | ActivitySignalKind::AnomalousOutboundExfiltration
            | ActivitySignalKind::DiskSnapshotCreated
            | ActivitySignalKind::DiskSnapshotSasExported
            | ActivitySignalKind::DiskImageOrGalleryExported => {
                exfil_or_abuse_signals.push(sig);
            }
            ActivitySignalKind::UnapprovedAiResourceCreated
            | ActivitySignalKind::UnauthorizedModelDeploymentBurst => {
                ai_provision_signals.push(sig);
            }
            ActivitySignalKind::AiEndpointUsageSpike => {
                ai_usage_spike_signals.push(sig);
            }
            ActivitySignalKind::HighCostResourceProvisioned
            | ActivitySignalKind::DataPlaneConsumptionSurge
            | ActivitySignalKind::RareRegionDeployment
            | ActivitySignalKind::StealthPersistenceMutated
            | ActivitySignalKind::PolicyExemptionOrBypassRegistered
            | ActivitySignalKind::QuotaIncreaseRequested
            | ActivitySignalKind::GuardrailOrResourceDeleted
            | ActivitySignalKind::AutonomousAgentRecursionBurst
            | ActivitySignalKind::OffHoursMassProvisioningBurst
            | ActivitySignalKind::DeniedProbeAttempt
            | ActivitySignalKind::BackupOrRecoveryNeutralized
            | ActivitySignalKind::CloudCmkOrCryptoTampered
            | ActivitySignalKind::MassDataWriteOrEncryptBurst
            | ActivitySignalKind::PolymorphicExecutionDrift
            | ActivitySignalKind::AgenticPiiHarvestCadence
            | ActivitySignalKind::TaintedIndirectExfilAttempt => {
                // Evaluated deterministically via generalized Zero-Day invariants INV-07..INV-15
                // and bridged directly into SecurityAlertNotification with State-Delta Escalation Cooldown.
            }
        }
    }

    // AP-15: Shadow-AI Provisioning (unapproved AOAI / multi-LLM deployment) + Excessive LLM Request/Token Burst
    // Separates Malicious Agent Abuse (Critical) vs Malfunctioning Runaway Agent Loop (High) with confounder control.
    const AI_DEPLOY_BURST_THRESHOLD: usize = 3;
    const AI_DEPLOY_BURST_WINDOW_MS: i64 = 600_000;
    let mut matched_spike_ids: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut emitted_ap15_keys: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();

    for prov in &ai_provision_signals {
        let burst_count = ai_provision_signals
            .iter()
            .filter(|other| {
                other.actor_id == prov.actor_id
                    && (other.event_time_ms - prov.event_time_ms).abs() <= AI_DEPLOY_BURST_WINDOW_MS
            })
            .count();
        let multi_model_burst = burst_count >= AI_DEPLOY_BURST_THRESHOLD
            || prov.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst;

        let correlated_spike = ai_usage_spike_signals.iter().find(|sp| {
            let delta = (sp.event_time_ms - prov.event_time_ms).abs();
            delta <= snapshot.correlation_window_ms
                && (sp.actor_id == prov.actor_id || sp.target_node_id == prov.target_node_id)
        });

        let target_node = nodes_by_id.get(prov.target_node_id.as_str()).copied();
        let target_name = target_node.map_or(prov.target_node_id.as_str(), |n| n.name.as_str());
        let target_rg = target_node.map_or("", |n| n.resource_group.as_str());
        let exposed_or_local_auth = target_node.is_some_and(|n| {
            n.is_internet_exposed || n.public_network_access_enabled || n.local_auth_enabled
        });
        let rbac_companion = config_tamper_signals.iter().any(|t| {
            t.actor_id == prov.actor_id
                && (t.event_time_ms - prov.event_time_ms).abs() <= snapshot.correlation_window_ms
        });
        let extreme_usage = correlated_spike.is_some_and(|sp| sp.anomaly_score_x100 >= 400);

        // Confounder suppression applies ONLY inside an active change window with zero exposure,
        // zero multi-model burst, zero RBAC tampering, and zero extreme token/request spike.
        if !target_rg.is_empty()
            && is_in_change_window(snapshot, target_rg)
            && !exposed_or_local_auth
            && !multi_model_burst
            && !rbac_companion
            && !extreme_usage
            && correlated_spike.is_none()
        {
            continue;
        }

        if let Some(spike) = correlated_spike {
            matched_spike_ids.insert(spike.signal_id.as_str());
            let key = (prov.actor_id.clone(), prov.target_node_id.clone());
            if !emitted_ap15_keys.insert(key) {
                continue;
            }
            let is_malicious = exposed_or_local_auth || rbac_companion || multi_model_burst || extreme_usage;
            let severity = if is_malicious {
                AttackPathSeverity::Critical
            } else {
                AttackPathSeverity::High
            };
            let pattern_label_en = if is_malicious {
                "MALICIOUS SHADOW-AI / AGENT ABUSE"
            } else {
                "RUNAWAY / MALFUNCTIONING AGENT LOOP"
            };
            let pattern_label_ko = if is_malicious {
                "[악의적 Shadow-AI · 비정상 Agent 남용]"
            } else {
                "[오작동 Agent 루프 · 과도한 LLM 호출]"
            };
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-15",
                    severity,
                    confidence_bps: if is_malicious { 9800 } else { 9100 },
                    is_active_attack_chain: true,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![
                        prov.actor_id.clone(),
                        prov.target_node_id.clone(),
                        spike.target_node_id.clone(),
                    ],
                    hop_relations: vec![SecurityRelation::ModifiedBy, SecurityRelation::CanRouteTo],
                    mitre_techniques: &["AML.T0048", "T1496", "T1078"],
                    blast_radius_score: if is_malicious { 96 } else { 84 },
                    choke_point_node_id: prov.target_node_id.clone(),
                    recommended_action_type: default_action_for_signature("AP-15", None),
                    summary_en: format!(
                        "{pattern_label_en}: Unapproved AOAI/LLM provisioning (`{}` · {burst_count} deploy signal(s)) by `{}` on `{}` correlated within {}ms with excessive LLM usage spike (z={:.2}, `{}`).",
                        prov.detail,
                        prov.actor_id,
                        target_name,
                        (spike.event_time_ms - prov.event_time_ms).abs(),
                        f64::from(spike.anomaly_score_x100) / 100.0,
                        spike.detail,
                    ),
                    summary_ko: format!(
                        "{pattern_label_ko} `{}`가 `{}`에 미승인 AOAI/다수 LLM 모델(`{}`, {burst_count}건)을 생성한 직후 {}ms 이내에 과도한 LLM 요청/토큰 폭주(z={:.2}, `{}`)가 연쇄 탐지되었습니다. 에이전트 주체 격리 및 모델 배포 차단을 검토하세요.",
                        prov.actor_id,
                        target_name,
                        prov.detail,
                        (spike.event_time_ms - prov.event_time_ms).abs(),
                        f64::from(spike.anomaly_score_x100) / 100.0,
                        spike.detail,
                    ),
                },
            ));
        } else if multi_model_burst || exposed_or_local_auth {
            let key = (prov.actor_id.clone(), prov.target_node_id.clone());
            if !emitted_ap15_keys.insert(key) {
                continue;
            }
            out.push(build_finding(
                snapshot,
                FindingSpec {
                    signature_id: "AP-15",
                    severity: AttackPathSeverity::High,
                    confidence_bps: 9000,
                    is_active_attack_chain: true,
                    is_canary_tripwire: false,
                    hop_node_ids: vec![prov.actor_id.clone(), prov.target_node_id.clone()],
                    hop_relations: vec![SecurityRelation::ModifiedBy],
                    mitre_techniques: &["AML.T0048", "T1496"],
                    blast_radius_score: 86,
                    choke_point_node_id: prov.target_node_id.clone(),
                    recommended_action_type: default_action_for_signature("AP-15", None),
                    summary_en: format!(
                        "UNAPPROVED SHADOW-AI PROVISIONING: `{}` created unapproved AOAI/LLM deployment burst ({burst_count} signals) on `{}` ({}).",
                        prov.actor_id, target_name, prov.detail,
                    ),
                    summary_ko: format!(
                        "[미승인 Shadow-AI 프로비저닝] `{}`가 `{}`에 미승인 AOAI/다수 LLM 모델 배포({burst_count}건, `{}`)를 생성했습니다. 승인 여부 확인 및 접근 통제를 점검하세요.",
                        prov.actor_id, target_name, prov.detail,
                    ),
                },
            ));
        }
    }

    for spike in &ai_usage_spike_signals {
        if matched_spike_ids.contains(spike.signal_id.as_str()) || spike.anomaly_score_x100 < 350 {
            continue;
        }
        let target_name = nodes_by_id
            .get(spike.target_node_id.as_str())
            .map_or(spike.target_node_id.as_str(), |n| n.name.as_str());
        out.push(build_finding(
            snapshot,
            FindingSpec {
                signature_id: "AP-15",
                severity: AttackPathSeverity::High,
                confidence_bps: 8800,
                is_active_attack_chain: true,
                is_canary_tripwire: false,
                hop_node_ids: vec![spike.actor_id.clone(), spike.target_node_id.clone()],
                hop_relations: vec![SecurityRelation::CanRouteTo],
                mitre_techniques: &["AML.T0029", "T1496"],
                blast_radius_score: 82,
                choke_point_node_id: spike.target_node_id.clone(),
                recommended_action_type: default_action_for_signature("AP-15", None),
                summary_en: format!(
                    "EXCESSIVE LLM REQUEST/TOKEN BURST: `{}` drove z={:.2} usage spike on `{}` ({}).",
                    spike.actor_id,
                    f64::from(spike.anomaly_score_x100) / 100.0,
                    target_name,
                    spike.detail,
                ),
                summary_ko: format!(
                    "[과도한 LLM 요청·토큰 폭주] `{}`가 `{}`에서 기준선 대비 z={:.2} 수준의 요청/토큰 폭주(`{}`)를 유발했습니다. 오작동 에이전트 루프 또는 악의적 남용 여부를 점검하세요.",
                    spike.actor_id,
                    target_name,
                    f64::from(spike.anomaly_score_x100) / 100.0,
                    spike.detail,
                ),
            },
        ));
    }

    // Correlate config-tampering + exfiltration/abuse within correlation_window_ms -> AP-12 Active Attack Chain
    for tamper in &config_tamper_signals {
        let on_account = super::is_account_signal(tamper);
        let correlated = exfil_or_abuse_signals.iter().find(|abuse| {
            let delta = (abuse.event_time_ms - tamper.event_time_ms).abs();
            delta <= snapshot.correlation_window_ms
                && (abuse.actor_id == tamper.actor_id
                    || abuse.target_node_id == tamper.target_node_id)
                && !(on_account && super::is_account_signal(abuse))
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
        } else if !on_account && tamper.anomaly_score_x100 >= 300 {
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

    super::account_alerts::findings(snapshot, out);
}

pub(super) fn compute_choke_points(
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
                    "`{name}`에 `{action_type}` 조치를 적용하면 총 {total}개(긴급 {critical}개)의 공격 경로가 동시에 차단됩니다."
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlertStateDeltaDecision {
    pub suppressed_by_cooldown: bool,
    pub suppressed_by_exemption: bool,
    pub held_by_change_window: bool,
    pub should_deliver_now: bool,
    pub escalated_state_delta: bool,
}

/// Fail-Closed State-Delta + Escalation Cooldown gate shared by `AP-01..15` and `INV-01..11`.
///
/// Resolves rapid 5s ARG polling alert storms without delaying genuine emergencies:
/// - Canary tripwires ALWAYS deliver immediately (`0s` latency).
/// - Active attack chains & `INV-07..11` bypass exemptions and change windows (Fail-Closed).
/// - When `active_incident_coalesce_seconds > 0` and an identical state was already delivered within
///   the coalesce window, repeats are coalesced UNLESS severity escalated, blast radius jumped
///   by >= 10, or a new actor spread into the incident (0s immediate re-delivery).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn alert_state_delta_gate(
    snapshot: &SubscriptionSecuritySnapshot,
    signature_id: &str,
    dedup_key: &str,
    target_node_id: &str,
    target_rg: &str,
    actor_id: &str,
    severity: AttackPathSeverity,
    blast_radius_score: u16,
    is_active_attack_chain: bool,
    is_canary_tripwire: bool,
) -> AlertStateDeltaDecision {
    let cooldown_ms = i64::try_from(snapshot.alert_cooldown_seconds)
        .unwrap_or(3600)
        .saturating_mul(1000);
    let fail_closed_invariant = matches!(
        signature_id,
        "INV-07"
            | "INV-08"
            | "INV-09"
            | "INV-10"
            | "INV-11"
            | "INV-12"
            | "INV-13"
            | "INV-14"
            | "INV-15"
    );
    let bypass_exemption_and_cw =
        is_canary_tripwire || is_active_attack_chain || fail_closed_invariant;

    let suppressed_by_exemption = !bypass_exemption_and_cw
        && is_active_exemption(
            &snapshot.exemptions,
            signature_id,
            target_node_id,
            snapshot.observed_at_ms,
        );

    let held_by_change_window = !bypass_exemption_and_cw
        && !target_rg.is_empty()
        && is_in_change_window(snapshot, target_rg);

    let (suppressed_by_cooldown, escalated_state_delta) = if is_canary_tripwire {
        (false, true)
    } else if is_active_attack_chain || fail_closed_invariant {
        let coalesce_ms = i64::try_from(snapshot.active_incident_coalesce_seconds)
            .unwrap_or(0)
            .saturating_mul(1000);
        if coalesce_ms == 0 {
            (false, true)
        } else if let Some(prev) = snapshot.active_incident_states.get(dedup_key) {
            let within_window = snapshot
                .observed_at_ms
                .saturating_sub(prev.last_emitted_at_ms)
                < coalesce_ms;
            let severity_escalated = severity < prev.last_severity;
            let blast_escalated =
                blast_radius_score >= prev.last_blast_radius.saturating_add(10);
            let actor_norm = actor_id.trim();
            let new_actor_spread = !actor_norm.is_empty()
                && !prev
                    .known_actors
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(actor_norm));
            let escalated = severity_escalated || blast_escalated || new_actor_spread;
            if within_window && !escalated {
                (true, false)
            } else {
                (false, escalated)
            }
        } else {
            (false, true)
        }
    } else {
        let suppressed = snapshot
            .recent_alert_timestamps_ms
            .get(dedup_key)
            .is_some_and(|last_ts| {
                snapshot.observed_at_ms.saturating_sub(*last_ts) < cooldown_ms
            });
        (suppressed, !suppressed)
    };

    let should_deliver_now =
        !suppressed_by_exemption && !suppressed_by_cooldown && !held_by_change_window;
    AlertStateDeltaDecision {
        suppressed_by_cooldown,
        suppressed_by_exemption,
        held_by_change_window,
        should_deliver_now,
        escalated_state_delta,
    }
}

pub(super) fn build_notifications(
    snapshot: &SubscriptionSecuritySnapshot,
    findings: &[AttackPathFinding],
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> Vec<SecurityAlertNotification> {
    let mut alerts = Vec::with_capacity(findings.len());
    let mut told = std::collections::BTreeSet::new();

    for f in findings {
        let dedup_key = dedup_key_for(
            &snapshot.subscription_id,
            &f.signature_id,
            &f.choke_point_node_id,
            &f.target_crown_jewel_id,
        );
        let target_rg = nodes_by_id
            .get(f.target_crown_jewel_id.as_str())
            .map_or("", |n| n.resource_group.as_str());
        if super::account_alerts::is_finding(f) {
            alerts.push(super::account_alerts::notification(snapshot, f, &mut told));
            continue;
        }
        let gate = alert_state_delta_gate(
            snapshot,
            &f.signature_id,
            &dedup_key,
            &f.target_crown_jewel_id,
            target_rg,
            &f.entry_node_id,
            f.severity,
            f.blast_radius_score,
            f.is_active_attack_chain,
            f.is_canary_tripwire,
        );
        let suppressed_by_exemption = gate.suppressed_by_exemption;
        let suppressed_by_cooldown = gate.suppressed_by_cooldown;
        let held_by_change_window = gate.held_by_change_window;
        let should_deliver_now = gate.should_deliver_now;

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

        // The rules about a setting name the resource; the others also know who did it.
        let gap = gap_of(&f.signature_id, &f.summary_en);
        let is_path = matches!(gap, "reachable" | "rights_reachable");
        let by_someone = f.is_active_attack_chain || f.is_canary_tripwire;
        let named = |id: &str| match nodes_by_id.get(id) {
            _ if id.eq_ignore_ascii_case(&snapshot.subscription_id) => String::from("subscription"),
            Some(node) if !is_azure_address(id) => node.name.clone(),
            _ => String::from(id),
        };
        let route: Vec<&str> = f.hop_node_ids.iter().map(|id| nodes_by_id.get(id.as_str()).map_or(id.as_str(), |n| n.name.as_str())).collect();
        let told = words(&Told {
            gap,
            target: &named(if is_path { &f.target_crown_jewel_id } else { &f.choke_point_node_id }),
            actor: if by_someone { &f.entry_node_id } else { "" },
            path: &if is_path { path_words(&route) } else { String::new() },
            ..Told::default()
        });
        // A rule without words of its own keeps its summary.
        let told = told.unwrap_or_else(|| AlertWords {
            title_ko: format!("보안 위험 발견: {choke_name}"),
            title_en: format!("Security risk found: {choke_name}"),
            body_ko: f.summary_ko.clone(),
            body_en: f.summary_en.clone(),
        });
        let AlertWords { title_ko, title_en, body_ko, body_en } = marked(&format!("[FDAI {}][{}]", f.severity.label(), f.signature_id), told);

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
