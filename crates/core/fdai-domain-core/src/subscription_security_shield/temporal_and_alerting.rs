//! Temporal activity signals (AP-10/12/13/14), Choke Point ranking, and HIL alerting.

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathFinding, AttackPathSeverity, ChokePointRecommendation,
    SecurityActivitySignal, SecurityAlertNotification, SecurityNode, SecurityRelation,
    SubscriptionSecuritySnapshot,
};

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
            | ActivitySignalKind::AnomalousOutboundExfiltration
            | ActivitySignalKind::DiskSnapshotCreated
            | ActivitySignalKind::DiskSnapshotSasExported
            | ActivitySignalKind::DiskImageOrGalleryExported => {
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

pub(super) fn build_notifications(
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
