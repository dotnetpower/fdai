// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Autonomous Unknown (Zero-Day) Vulnerability Prediction, Invariant Violation Reasoning,
//! Pearl Rung 2 Counterfactual Blast-Radius Simulation, and Silent-Disappearance Detection.
//!
//! Zero `unsafe`, zero panics, zero hardcoded pass scores. Grounded in FDAI's Pearl Rung 1-3
//! causal ontology (`crate::causal_ontology`) and subscription attack-path shield
//! (`crate::subscription_security_shield`).
#![deny(clippy::all)]

use fdai_contracts::subscription_security::AttackPathSeverity;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvariantViolationRecord {
    pub invariant_id: String,
    pub violated: bool,
    pub severity_score: u16,
    pub evidence_summary: String,
}

/// Declarative Security Invariant DSL rule that holds across unknown/Zero-CVE threats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityInvariantRule {
    pub id: &'static str,
    pub title: &'static str,
    pub severity: AttackPathSeverity,
    pub mitre: &'static str,
    pub description_ko: &'static str,
}

/// Canonical Security Invariant DSL container evaluated against every subscription snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityInvariantDsl {
    pub schema_version: &'static str,
    pub rules: Vec<SecurityInvariantRule>,
    pub cumulative_intent_risk_threshold: u16,
}

impl Default for SecurityInvariantDsl {
    fn default() -> Self {
        Self {
            schema_version: "1.0.0",
            cumulative_intent_risk_threshold: 250,
            rules: vec![
                SecurityInvariantRule {
                    id: "INV-01",
                    title: "Trust-Boundary Crown-Jewel Isolation",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1190",
                    description_ko: "외부·신뢰경계 밖 노출 노드는 검증된 방어 억제기 없이 핵심 자산이나 RBAC 변경 권한에 도달할 수 없다.",
                },
                SecurityInvariantRule {
                    id: "INV-02",
                    title: "Anti-Wiper & Ransomware Immutability",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1485/T1486",
                    description_ko: "핵심 자산의 삭제 잠금(CanNotDelete)·Key Vault Purge Protection·증적 WORM 잠금은 반드시 유지되어야 한다.",
                },
                SecurityInvariantRule {
                    id: "INV-03",
                    title: "Identity Sovereignty & Single-MI Isolation",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1528/T1552.005",
                    description_ko: "단일 워크로드에 복수 고권한 MI 결속, 정적 로컬키 허용, 비정상 OAuth/토큰 리플레이·권한상승은 금지된다.",
                },
                SecurityInvariantRule {
                    id: "INV-04",
                    title: "Telemetry & Guardrail Non-Disappearance",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1562.008",
                    description_ko: "Defender·Azure Policy·감사 로그 수집이 쿼터 상한이나 비인가 조작으로 침묵 소실되어서는 안 된다.",
                },
                SecurityInvariantRule {
                    id: "INV-05",
                    title: "Connected-System & Supply-Chain Boundary",
                    severity: AttackPathSeverity::High,
                    mitre: "T1195/T1199",
                    description_ko: "무제한 아웃바운드·미서명 이미지·Trusted Launch 미적용 러너·Policy 없는 광역 쓰기 우회는 금지된다.",
                },
                SecurityInvariantRule {
                    id: "INV-06",
                    title: "Cumulative Intent Risk Ceiling (Split-Task Evasion Guard)",
                    severity: AttackPathSeverity::High,
                    mitre: "AML.T0048",
                    description_ko: "개별 호출이 저위험으로 보이더라도 주체·세션 누적 위험 점수가 임계치를 초과하면 분할 공격으로 전환한다.",
                },
                SecurityInvariantRule {
                    id: "INV-07",
                    title: "Resource Provisioning x Financial Burn-Rate Velocity Bound",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1496/T1578",
                    description_ko: "미승인 고비용 SKU(PTU·GPU H100/A100·Ultra Disk·Marketplace SaaS) 프로비저닝이나 시간당 비용 소진 속도 상한 초과를 즉시 차단·경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-08",
                    title: "Control-Plane x Data-Plane Closed-Loop Consumption Causality",
                    severity: AttackPathSeverity::Critical,
                    mitre: "AML.T0048/T1496",
                    description_ko: "정당 인증 주체의 제어면 리소스 생성·확장 직후 데이터면 소비·호출·토큰·RU/s·Egress·로그 수집 폭주가 연쇄 결합되면 즉시 경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-09",
                    title: "Spatial, Temporal & Identity Baseline Sovereignty",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1535/T1098.001/T1599",
                    description_ko: "미사용 Rare Region 배포, SPN/App 자격증명·FIC 은밀 추가, 커스텀 역할 변조, Runbook·Cross-Tenant Peering 스텔스 지속성을 금지한다.",
                },
                SecurityInvariantRule {
                    id: "INV-10",
                    title: "Governance, Policy Exemption & Quota Anti-Bypass Integrity",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1562.001/T1578",
                    description_ko: "Azure Policy Exemption 무단 등록, DoNotEnforce 전환, Quota 상향 자동 제출, 가드레일·잠금 삭제를 변경창과 무관하게 즉시 경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-11",
                    title: "Autonomous Agent Execution & Recursion Budget Bound",
                    severity: AttackPathSeverity::Critical,
                    mitre: "AML.T0103/AML.T0029",
                    description_ko: "자율 에이전트의 재귀 호출 폭주, 단시간 다중 리소스 변이 팬아웃, 프롬프트 인젝션 연동 실행을 실행 예산 경계에서 선제 경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-12",
                    title: "Long-Horizon (24h) Failure-to-Success Breakout & Hot-CVE Guard",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1110/T1190/T1078",
                    description_ko: "장기(24시간) 반복 실패 탐색 직후 단 1회 성공으로 전환되는 초고속 Breakout 상전이 및 Hot-CVE 72시간 노출 창 탐색을 즉시 경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-13",
                    title: "Agentic Ransomware 5-Stage Kill-Chain & Cloud Backup/CMK Guard",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1486/T1490/T1485",
                    description_ko: "30분 내 3단계 이상 킬체인 가속 또는 백업·복구 무력화와 CMK 교체·대량 쓰기 결합형 클라우드 랜섬웨어를 즉시 차단·경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-14",
                    title: "Polymorphic Runtime Drift (Hash-Churn) & Agentic PII Cadence Guard",
                    severity: AttackPathSeverity::Critical,
                    mitre: "T1027/T1059/T1530",
                    description_ko: "시그니처 없이 반복 해시 변이·파일리스 실행 이탈(Provenance) 및 기계적 저지터 반복 열거 기반 대량 PII 수확을 즉시 경보한다.",
                },
                SecurityInvariantRule {
                    id: "INV-15",
                    title: "2-Hop Indirect Prompt Injection Taint-to-Sink Exfiltration Guard",
                    severity: AttackPathSeverity::Critical,
                    mitre: "AML.T0051.001/AML.T0053/T1041",
                    description_ko: "비신뢰 외부 입력으로 오염된 AI 세션이 내부 기밀 읽기 후 외부 싱크(URL/이메일/웹훅/MCP)로 유출을 시도하면 도구를 강등하고 즉시 경보한다.",
                },
            ],
        }
    }
}

/// Heartbeat liveness observation for a mandatory security sensor/guardrail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensorHeartbeatObservation {
    pub sensor_id: String,
    pub sensor_kind: String,
    pub last_seen_ms: i64,
    pub max_silence_ms: i64,
    pub expected_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SilentDisappearanceFinding {
    pub sensor_id: String,
    pub sensor_kind: String,
    pub silent_duration_ms: i64,
    pub severity: AttackPathSeverity,
    pub reason_ko: String,
}

/// Pearl Rung 2 Counterfactual compromise simulation result for one hypothetical breach point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterfactualBlastResult {
    pub compromised_node_id: String,
    pub reachable_crown_jewels: Vec<String>,
    pub uncertain_inhibitor_edges: usize,
    pub inhibited_edges: usize,
    pub blast_radius_score: u16,
    pub top_choke_point: String,
}

/// 5-tuple novelty observation for first-seen behavioral detection (`PLAN-010`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActivityFiveTuple {
    pub actor_id: String,
    pub action: String,
    pub resource_group: String,
    pub asn: String,
    pub user_agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoveltyEvaluation {
    pub is_first_seen: bool,
    pub novelty_risk_score: u16,
    pub reason: String,
}

/// Multi-layer weak-signal correlation input (`PLAN-004`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeakSignalEvent {
    pub layer: String,
    pub actor_id: String,
    pub target_id: String,
    pub event_time_ms: i64,
    pub risk_points: u16,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeakSignalChainVerdict {
    pub escalated: bool,
    pub actor_id: String,
    pub distinct_layers: usize,
    pub cumulative_risk: u16,
    pub summary_ko: String,
}

/// Deterministically compute bounded cumulative intent risk (`PLAN-009`, GTG-1002 split-task guard).
#[must_use]
pub fn compute_cumulative_intent_risk(event_risks: &[u16], novelty_bonus: u16) -> u16 {
    let sum = event_risks
        .iter()
        .fold(0_u16, |acc, &v| acc.saturating_add(v));
    sum.saturating_add(novelty_bonus).min(1000)
}

/// Evaluate whether an observed 5-tuple is novel against the historical 90-day baseline (`PLAN-010`).
#[must_use]
pub fn evaluate_first_seen_novelty(
    observed: &ActivityFiveTuple,
    known_baseline: &BTreeSet<ActivityFiveTuple>,
) -> NoveltyEvaluation {
    if known_baseline.contains(observed) {
        return NoveltyEvaluation {
            is_first_seen: false,
            novelty_risk_score: 0,
            reason: String::from("observed_in_90d_baseline"),
        };
    }
    let actor_seen = known_baseline
        .iter()
        .any(|b| b.actor_id == observed.actor_id);
    let asn_seen = known_baseline
        .iter()
        .any(|b| b.actor_id == observed.actor_id && b.asn == observed.asn);
    let score = if !actor_seen {
        95
    } else if !asn_seen {
        80
    } else {
        55
    };
    NoveltyEvaluation {
        is_first_seen: true,
        novelty_risk_score: score,
        reason: if !actor_seen {
            String::from("first_seen_actor_in_subscription")
        } else if !asn_seen {
            String::from("first_seen_asn_for_actor_possible_token_replay")
        } else {
            String::from("first_seen_action_or_rg_tuple")
        },
    }
}

pub const FUTURE_CLOCK_SKEW_LIMIT_MS: i64 = 60_000;

/// Detect BYOVD / self-erasing edge log / Defender or Audit silence (`PLAN-011`, `HACK-52/55`).
/// Red-team hardened (`RT-SEC-07`): rejects forged future timestamps (`last_seen_ms > now_ms + 60s`)
/// and fail-closes on non-positive `max_silence_ms`.
#[must_use]
pub fn detect_silent_disappearance(
    observations: &[SensorHeartbeatObservation],
    now_ms: i64,
) -> Vec<SilentDisappearanceFinding> {
    let mut findings = Vec::new();
    for obs in observations {
        if !obs.expected_active {
            continue;
        }
        if obs.max_silence_ms <= 0 {
            findings.push(SilentDisappearanceFinding {
                sensor_id: obs.sensor_id.clone(),
                sensor_kind: obs.sensor_kind.clone(),
                silent_duration_ms: 0,
                severity: AttackPathSeverity::Critical,
                reason_ko: format!(
                    "[침묵 소실 설정 변조 P0] 보안 센서 `{}`({})의 `max_silence_ms`({})가 0 이하로 변조되었습니다.",
                    obs.sensor_id, obs.sensor_kind, obs.max_silence_ms
                ),
            });
            continue;
        }
        if obs.last_seen_ms > now_ms.saturating_add(FUTURE_CLOCK_SKEW_LIMIT_MS) {
            findings.push(SilentDisappearanceFinding {
                sensor_id: obs.sensor_id.clone(),
                sensor_kind: obs.sensor_kind.clone(),
                silent_duration_ms: obs.last_seen_ms.saturating_sub(now_ms),
                severity: AttackPathSeverity::Critical,
                reason_ko: format!(
                    "[타임스탬프 위조 P0] 보안 센서 `{}`({})의 `last_seen_ms`가 현재 시각보다 미래로 위조되었습니다(우회 시도 의심).",
                    obs.sensor_id, obs.sensor_kind
                ),
            });
            continue;
        }
        let silent_ms = now_ms.saturating_sub(obs.last_seen_ms);
        if silent_ms > obs.max_silence_ms {
            findings.push(SilentDisappearanceFinding {
                sensor_id: obs.sensor_id.clone(),
                sensor_kind: obs.sensor_kind.clone(),
                silent_duration_ms: silent_ms,
                severity: AttackPathSeverity::Critical,
                reason_ko: format!(
                    "[침묵 소실 P0] 보안 센서 `{}`({})의 하트비트가 {}ms 동안 소실되었습니다(허용 상한 {}ms). BYOVD/로그 삭제/방어 무력화 침해를 즉시 조사하세요.",
                    obs.sensor_id, obs.sensor_kind, silent_ms, obs.max_silence_ms
                ),
            });
        }
    }
    findings
}

/// Correlate weak signals across >= 2 distinct telemetry layers within any sliding `window_ms` (`PLAN-004`).
/// Red-team hardened (`RT-SEC-06`): case-normalizes `actor_id` and uses a true two-pointer sliding window
/// so trailing benign noise events can never evict an earlier attack burst.
#[must_use]
pub fn correlate_multilayer_weak_signals(
    events: &[WeakSignalEvent],
    window_ms: i64,
    escalation_threshold: u16,
) -> Vec<WeakSignalChainVerdict> {
    let mut by_actor: BTreeMap<String, Vec<&WeakSignalEvent>> = BTreeMap::new();
    for ev in events {
        by_actor
            .entry(ev.actor_id.trim().to_ascii_lowercase())
            .or_default()
            .push(ev);
    }

    let mut verdicts = Vec::new();
    for (actor, mut list) in by_actor {
        list.sort_by_key(|e| e.event_time_ms);
        let mut sliding_window_best: Option<(usize, u16)> = None;
        let mut left = 0_usize;
        for right in 0..list.len() {
            while left < right
                && list[right]
                    .event_time_ms
                    .saturating_sub(list[left].event_time_ms)
                    > window_ms
            {
                left += 1;
            }
            let slice = &list[left..=right];
            let mut layers = BTreeSet::new();
            let mut risk_vec = Vec::with_capacity(slice.len());
            for ev in slice {
                layers.insert(ev.layer.trim().to_ascii_lowercase());
                risk_vec.push(ev.risk_points);
            }
            let distinct_layers = layers.len();
            let layer_bonus = u16::try_from(distinct_layers.saturating_mul(25)).unwrap_or(100);
            let cumulative_risk = compute_cumulative_intent_risk(&risk_vec, layer_bonus);
            if distinct_layers >= 2 && cumulative_risk >= escalation_threshold {
                let replace = sliding_window_best.is_none_or(|(best_l, best_r)| {
                    cumulative_risk > best_r
                        || (cumulative_risk == best_r && distinct_layers > best_l)
                });
                if replace {
                    sliding_window_best = Some((distinct_layers, cumulative_risk));
                }
            }
        }
        if let Some((distinct_layers, cumulative_risk)) = sliding_window_best {
            verdicts.push(WeakSignalChainVerdict {
                escalated: true,
                actor_id: actor.clone(),
                distinct_layers,
                cumulative_risk,
                summary_ko: format!(
                    "[다계층 약신호 연쇄 실제 적용 전환] 주체 `{actor}`에서 {distinct_layers}개 계층의 이상 신호가 {window_ms}ms 슬라이딩 창 내 결합되었습니다(누적 위험점수 {cumulative_risk})."
                ),
            });
        }
    }
    verdicts
}

/// Evaluate all declarative Security Invariant DSL rules against a live subscription snapshot (`PLAN-001`).
/// Red-team hardened (`RT-SEC-08`): `INV-01` checks multi-hop BFS reachability to crown jewels,
/// and `INV-06` aggregates cumulative intent risk per case-normalized actor.
mod agentic_killchain_invariants;
mod cost_and_stealth_invariants;
mod declarative_pattern_eval;
mod posture_gaps;
mod invariants_and_blast;
pub use agentic_killchain_invariants::{
    evaluate_agentic_killchain_invariants, killchain_stage_for_signal,
};
pub use declarative_pattern_eval::{evaluate_declarative_pattern_ast, DeclarativePatternMatch};
pub use cost_and_stealth_invariants::{evaluate_cost_and_stealth_invariants, is_off_hours_local};
pub use posture_gaps::{deletion_gap_severity, is_under_attack, posture_gap, PostureGap};
pub use invariants_and_blast::{
    evaluate_security_invariants, simulate_counterfactual_compromise,
};

#[cfg(test)]
mod tests;
