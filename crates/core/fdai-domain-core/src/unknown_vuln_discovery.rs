//! Autonomous Unknown (Zero-Day) Vulnerability Prediction, Invariant Violation Reasoning,
//! Pearl Rung 2 Counterfactual Blast-Radius Simulation, and Silent-Disappearance Detection.
//!
//! Zero `unsafe`, zero panics, zero hardcoded pass scores. Grounded in FDAI's Pearl Rung 1-3
//! causal ontology (`crate::causal_ontology`) and subscription attack-path shield
//! (`crate::subscription_security_shield`).
#![deny(clippy::all)]

use crate::causal_ontology::{evaluate_unless_inhibition, CausalEdge, UnlessVerdict};
use fdai_contracts::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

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
                    description_ko: "개별 호출이 저위험으로 보이더라도 주체·세션 누적 위험 점수가 임계치를 초과하면 분할 공격으로 승격한다.",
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
                    "[다계층 약신호 연쇄 승격] 주체 `{actor}`에서 {distinct_layers}개 계층의 이상 신호가 {window_ms}ms 슬라이딩 창 내 결합되었습니다(누적 위험점수 {cumulative_risk})."
                ),
            });
        }
    }
    verdicts
}

/// Evaluate all declarative Security Invariant DSL rules against a live subscription snapshot (`PLAN-001`).
/// Red-team hardened (`RT-SEC-08`): `INV-01` checks multi-hop BFS reachability to crown jewels,
/// and `INV-06` aggregates cumulative intent risk per case-normalized actor.
#[must_use]
pub fn evaluate_security_invariants(
    dsl: &SecurityInvariantDsl,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<InvariantViolationRecord> {
    let mut results = Vec::with_capacity(dsl.rules.len());

    // INV-01: Direct OR multi-hop untrusted exposure reaching crown jewels or RBAC mutation
    let exposed_crown = snapshot.nodes.iter().any(|n| {
        (n.is_crown_jewel || n.kind == SecurityNodeKind::KeyVault || n.kind == SecurityNodeKind::Database)
            && (n.is_internet_exposed || n.is_azure_cloud_exposed || n.public_network_access_enabled)
    });
    let mut adj_map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in &snapshot.edges {
        adj_map.entry(e.from.as_str()).or_default().push(e.to.as_str());
    }
    let crown_ids: BTreeSet<&str> = snapshot
        .nodes
        .iter()
        .filter(|n| {
            n.is_crown_jewel
                || n.is_evidence_store
                || matches!(
                    n.kind,
                    SecurityNodeKind::KeyVault
                        | SecurityNodeKind::Database
                        | SecurityNodeKind::SubscriptionControlPlane
                )
        })
        .map(|n| n.node_id.as_str())
        .collect();
    let mut multi_hop_exposed_crown = false;
    for entry in &snapshot.nodes {
        if !(entry.is_internet_exposed
            || entry.is_azure_cloud_exposed
            || entry.public_network_access_enabled
            || matches!(entry.kind, SecurityNodeKind::Internet | SecurityNodeKind::PublicEndpoint))
        {
            continue;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut q: VecDeque<(&str, usize)> = VecDeque::new();
        seen.insert(entry.node_id.as_str());
        q.push_back((entry.node_id.as_str(), 0));
        while let Some((cur, depth)) = q.pop_front() {
            if depth >= 6 {
                continue;
            }
            if let Some(nexts) = adj_map.get(cur) {
                for &nxt in nexts {
                    if crown_ids.contains(nxt) {
                        multi_hop_exposed_crown = true;
                        break;
                    }
                    if seen.insert(nxt) {
                        q.push_back((nxt, depth + 1));
                    }
                }
            }
            if multi_hop_exposed_crown {
                break;
            }
        }
        if multi_hop_exposed_crown {
            break;
        }
    }
    let unconstrained_rbac = snapshot
        .edges
        .iter()
        .any(|e| e.relation == SecurityRelation::CanMutateRbac);
    let inv01_violated = exposed_crown || multi_hop_exposed_crown || unconstrained_rbac;
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-01"),
        violated: inv01_violated,
        severity_score: if inv01_violated { 98 } else { 0 },
        evidence_summary: format!(
            "exposed_crown={exposed_crown}, multi_hop_exposed_crown={multi_hop_exposed_crown}, unconstrained_rbac={unconstrained_rbac}"
        ),
    });

    // INV-02: Anti-wiper & ransomware immutability
    let anti_wiper_gap = snapshot.nodes.iter().any(|n| {
        (n.is_crown_jewel && !n.resource_lock_can_not_delete)
            || (n.kind == SecurityNodeKind::KeyVault && !n.purge_protection_enabled)
            || (n.is_evidence_store && !n.worm_locked)
    });
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-02"),
        violated: anti_wiper_gap,
        severity_score: if anti_wiper_gap { 96 } else { 0 },
        evidence_summary: format!("anti_wiper_or_worm_gap={anti_wiper_gap}"),
    });

    // INV-03: Identity sovereignty (no local auth on sensitive planes, no multi-MI co-location)
    let local_auth_gap = snapshot.nodes.iter().any(|n| {
        n.local_auth_enabled
            && matches!(
                n.kind,
                SecurityNodeKind::KeyVault
                    | SecurityNodeKind::Database
                    | SecurityNodeKind::StorageAccount
                    | SecurityNodeKind::ContainerRegistry
                    | SecurityNodeKind::AiEndpoint
                    | SecurityNodeKind::ContainerCluster
            )
    });
    let mut mi_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &snapshot.edges {
        if e.relation == SecurityRelation::HasIdentity {
            *mi_counts.entry(e.from.as_str()).or_insert(0) += 1;
        }
    }
    let multi_mi = mi_counts.values().any(|&c| c >= 2);
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-03"),
        violated: local_auth_gap || multi_mi,
        severity_score: if local_auth_gap || multi_mi { 88 } else { 0 },
        evidence_summary: format!("local_auth_gap={local_auth_gap}, multi_mi_colocation={multi_mi}"),
    });

    // INV-04: Telemetry & guardrail non-disappearance
    let guardrail_gap = snapshot.nodes.iter().any(|n| {
        n.daily_log_quota_capped
            || (n.kind == SecurityNodeKind::SubscriptionControlPlane
                && (!n.defender_enabled || !n.azure_policy_guardrail_enabled))
    }) || snapshot
        .activity_signals
        .iter()
        .any(|s| matches!(s.kind, ActivitySignalKind::LogQuotaExhausted | ActivitySignalKind::PolicyAssignmentDeleted | ActivitySignalKind::ResourceLockDeleted));
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-04"),
        violated: guardrail_gap,
        severity_score: if guardrail_gap { 94 } else { 0 },
        evidence_summary: format!("guardrail_or_telemetry_gap={guardrail_gap}"),
    });

    // INV-05: Connected-system & supply-chain boundary
    let supply_chain_gap = snapshot
        .edges
        .iter()
        .any(|e| e.relation == SecurityRelation::UnrestrictedEgressToInternet)
        || snapshot
            .nodes
            .iter()
            .any(|n| n.kind == SecurityNodeKind::RunnerHost && !n.trusted_launch_enabled)
        || snapshot
            .activity_signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::UnsignedImageDeployed);
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-05"),
        violated: supply_chain_gap,
        severity_score: if supply_chain_gap { 86 } else { 0 },
        evidence_summary: format!("supply_chain_or_egress_gap={supply_chain_gap}"),
    });

    // INV-06: Per-actor cumulative intent risk across signals (split-task / multi-signal abuse)
    let mut per_actor_signal_risk: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for s in &snapshot.activity_signals {
        let scaled = s.anomaly_score_x100 / 4;
        let pts = u16::try_from(scaled.clamp(15, 250)).unwrap_or(250);
        per_actor_signal_risk
            .entry(s.actor_id.trim().to_ascii_lowercase())
            .or_default()
            .push(pts);
    }
    let max_actor_cumulative = per_actor_signal_risk
        .values()
        .map(|risks| compute_cumulative_intent_risk(risks, 0))
        .max()
        .unwrap_or(0);
    let inv06_violated = max_actor_cumulative >= dsl.cumulative_intent_risk_threshold;
    results.push(InvariantViolationRecord {
        invariant_id: String::from("INV-06"),
        violated: inv06_violated,
        severity_score: if inv06_violated {
            max_actor_cumulative.min(100)
        } else {
            0
        },
        evidence_summary: format!(
            "max_actor_cumulative_risk={max_actor_cumulative}, threshold={}",
            dsl.cumulative_intent_risk_threshold
        ),
    });

    results
}

/// Pearl Rung 2 Counterfactual Compromise Simulator (`do(compromise(X)=1)` × 3-valued `unless` inhibitors).
/// Predicts unknown zero-day blast radius BEFORE any exploit occurs (`PLAN-002`, `PLAN-003`, `PLAN-006`).
#[must_use]
pub fn simulate_counterfactual_compromise(
    snapshot: &SubscriptionSecuritySnapshot,
    active_inhibitors: &BTreeMap<String, Option<bool>>,
) -> Vec<CounterfactualBlastResult> {
    let nodes_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();
    let mut adj: BTreeMap<&str, Vec<(&str, CausalEdge)>> = BTreeMap::new();
    for edge in &snapshot.edges {
        let mut inhibitors = Vec::new();
        match edge.relation {
            SecurityRelation::ExposesToInternet | SecurityRelation::ExposesToAzureCloud => {
                inhibitors.push(String::from("edge_waf_and_private_link"));
            }
            SecurityRelation::CanMutateRbac | SecurityRelation::CanDisableGuardrail => {
                inhibitors.push(String::from("azure_policy_deny_and_abac"));
            }
            SecurityRelation::HasIdentity | SecurityRelation::CanReadSecret => {
                inhibitors.push(String::from("single_mi_and_private_kv"));
            }
            SecurityRelation::UnrestrictedEgressToInternet => {
                inhibitors.push(String::from("azure_firewall_fqdn_udr"));
            }
            _ => {}
        }
        adj.entry(edge.from.as_str()).or_default().push((
            edge.to.as_str(),
            CausalEdge {
                from: edge.from.clone(),
                to: edge.to.clone(),
                weight: 1.0,
                unless_inhibitors: inhibitors,
            },
        ));
    }

    let mut results = Vec::new();
    for start in &snapshot.nodes {
        // Hypothetically compromise every workload, runner, endpoint, human principal, or internet node
        if !matches!(
            start.kind,
            SecurityNodeKind::Internet
                | SecurityNodeKind::PublicEndpoint
                | SecurityNodeKind::ComputeWorkload
                | SecurityNodeKind::ContainerCluster
                | SecurityNodeKind::RunnerHost
                | SecurityNodeKind::HumanPrincipal
        ) {
            continue;
        }

        let mut visited: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<(&str, usize, Option<&str>)> = VecDeque::new();
        visited.insert(start.node_id.as_str());
        queue.push_back((start.node_id.as_str(), 0, None));

        let mut crown_jewels = BTreeSet::new();
        let mut uncertain_edges = 0_usize;
        let mut inhibited_edges = 0_usize;
        let mut first_hop_counts: BTreeMap<&str, usize> = BTreeMap::new();

        // Red-team hardened (`RT-SEC-09`): dynamically normalize EVERY inhibitor declared on graph edges
        // so any unmeasured inhibitor evaluates as `UnlessVerdict::Unknown` (never silently `Allow`).
        let mut normalized_inhibitors = active_inhibitors.clone();
        for edge_vec in adj.values() {
            for (_, cedge) in edge_vec {
                for inh in &cedge.unless_inhibitors {
                    normalized_inhibitors.entry(inh.clone()).or_insert(None);
                }
            }
        }

        while let Some((curr, depth, first_hop)) = queue.pop_front() {
            if depth >= 6 {
                continue;
            }
            let Some(outs) = adj.get(curr) else {
                continue;
            };
            for (next, cedge) in outs {
                match evaluate_unless_inhibition(cedge, &normalized_inhibitors) {
                    UnlessVerdict::Inhibit => {
                        inhibited_edges += 1;
                        continue;
                    }
                    UnlessVerdict::Unknown => {
                        // Epistemic safety: unknown inhibitor cannot guarantee protection!
                        uncertain_edges += 1;
                    }
                    UnlessVerdict::Allow => {}
                }
                let hop_anchor = first_hop.unwrap_or(*next);
                if let Some(n) = nodes_by_id.get(*next) {
                    if n.is_crown_jewel
                        || n.is_evidence_store
                        || matches!(
                            n.kind,
                            SecurityNodeKind::KeyVault
                                | SecurityNodeKind::Database
                                | SecurityNodeKind::SubscriptionControlPlane
                        )
                    {
                        crown_jewels.insert(n.node_id.clone());
                        *first_hop_counts.entry(hop_anchor).or_insert(0) += 1;
                    }
                }
                if visited.insert(*next) {
                    queue.push_back((*next, depth + 1, Some(hop_anchor)));
                }
            }
        }

        if !crown_jewels.is_empty() {
            let top_choke = first_hop_counts
                .into_iter()
                .max_by_key(|(_, cnt)| *cnt)
                .map_or_else(|| start.node_id.clone(), |(id, _)| String::from(id));
            let score = u16::try_from(
                (crown_jewels.len().saturating_mul(25) + uncertain_edges.saturating_mul(10)).min(100),
            )
            .unwrap_or(100);
            results.push(CounterfactualBlastResult {
                compromised_node_id: start.node_id.clone(),
                reachable_crown_jewels: crown_jewels.into_iter().collect(),
                uncertain_inhibitor_edges: uncertain_edges,
                inhibited_edges,
                blast_radius_score: score,
                top_choke_point: top_choke,
            });
        }
    }

    results.sort_by(|a, b| {
        b.blast_radius_score
            .cmp(&a.blast_radius_score)
            .then_with(|| a.compromised_node_id.cmp(&b.compromised_node_id))
    });
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{SecurityActivitySignal, SecurityEdge};

    #[test]
    fn invariant_dsl_passes_on_hardened_and_flags_violations_on_exposed_snapshot() {
        let dsl = SecurityInvariantDsl::default();
        let mut clean = SubscriptionSecuritySnapshot::new("sub-clean", 1_750_000_000_000);
        let mut sub_cp = SecurityNode::hardened_default(
            "sub-cp",
            SecurityNodeKind::SubscriptionControlPlane,
            "Microsoft.Subscription/controlPlane",
            "subscription",
            "sub-clean",
        );
        sub_cp.is_crown_jewel = true;
        clean.nodes.push(sub_cp);
        let clean_res = evaluate_security_invariants(&dsl, &clean);
        assert!(clean_res.iter().all(|r| !r.violated));

        let mut dirty = clean.clone();
        let mut kv = SecurityNode::hardened_default(
            "kv-1",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-app",
            "kv-app",
        );
        kv.is_crown_jewel = true;
        kv.public_network_access_enabled = true;
        kv.purge_protection_enabled = false;
        kv.local_auth_enabled = true;
        dirty.nodes.push(kv);
        dirty.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("s1"),
            event_time_ms: 1_750_000_000_000,
            actor_id: String::from("sp-1"),
            target_node_id: String::from("kv-1"),
            kind: ActivitySignalKind::LogQuotaExhausted,
            anomaly_score_x100: 1200,
            detail: String::from("quota exhausted"),
        });

        let dirty_res = evaluate_security_invariants(&dsl, &dirty);
        assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-01" && r.violated));
        assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-02" && r.violated));
        assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-03" && r.violated));
        assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-04" && r.violated));
        assert!(dirty_res.iter().any(|r| r.invariant_id == "INV-06" && r.violated));
    }

    #[test]
    fn counterfactual_compromise_respects_three_valued_unless_inhibitors() {
        let mut snap = SubscriptionSecuritySnapshot::new("sub-cf", 1_750_000_000_000);
        let mut internet = SecurityNode::hardened_default(
            "internet",
            SecurityNodeKind::Internet,
            "external.internet",
            "external",
            "Internet",
        );
        internet.is_internet_exposed = true;
        let vm = SecurityNode::hardened_default(
            "vm-web",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-web",
            "vm-web",
        );
        let mut kv = SecurityNode::hardened_default(
            "kv-prod",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-core",
            "kv-prod",
        );
        kv.is_crown_jewel = true;
        snap.nodes = vec![internet, vm, kv];
        snap.edges = vec![
            SecurityEdge {
                from: String::from("internet"),
                to: String::from("vm-web"),
                relation: SecurityRelation::ExposesToInternet,
                detail: String::from("public web"),
                port: Some(443),
                privilege_level: String::from("public"),
            },
            SecurityEdge {
                from: String::from("vm-web"),
                to: String::from("kv-prod"),
                relation: SecurityRelation::CanReadSecret,
                detail: String::from("KV access"),
                port: Some(443),
                privilege_level: String::from("reader"),
            },
        ];

        // Unknown inhibitors -> epistemic safety escalates blast radius!
        let unknown_map: BTreeMap<String, Option<bool>> = BTreeMap::new();
        let unguarded = simulate_counterfactual_compromise(&snap, &unknown_map);
        assert!(!unguarded.is_empty());
        assert!(unguarded[0].uncertain_inhibitor_edges >= 1);

        // Verified active inhibitors -> blocks counterfactual path!
        let mut guarded_map: BTreeMap<String, Option<bool>> = BTreeMap::new();
        guarded_map.insert(String::from("edge_waf_and_private_link"), Some(true));
        guarded_map.insert(String::from("single_mi_and_private_kv"), Some(true));
        let guarded = simulate_counterfactual_compromise(&snap, &guarded_map);
        assert!(guarded.is_empty());
    }

    #[test]
    fn detects_silent_disappearance_novelty_and_multilayer_weak_signals() {
        let silent = detect_silent_disappearance(
            &[SensorHeartbeatObservation {
                sensor_id: String::from("defender-aks"),
                sensor_kind: String::from("DefenderForContainers"),
                last_seen_ms: 1_000,
                max_silence_ms: 60_000,
                expected_active: true,
            }],
            200_000,
        );
        assert_eq!(silent.len(), 1);
        assert_eq!(silent[0].severity, AttackPathSeverity::Critical);

        let mut base = BTreeSet::new();
        base.insert(ActivityFiveTuple {
            actor_id: String::from("alice"),
            action: String::from("read"),
            resource_group: String::from("rg-app"),
            asn: String::from("AS1000"),
            user_agent: String::from("azcli"),
        });
        let replay = ActivityFiveTuple {
            actor_id: String::from("alice"),
            action: String::from("read"),
            resource_group: String::from("rg-app"),
            asn: String::from("AS99999"),
            user_agent: String::from("python-requests"),
        };
        let nov = evaluate_first_seen_novelty(&replay, &base);
        assert!(nov.is_first_seen);
        assert_eq!(nov.novelty_risk_score, 80);

        let chains = correlate_multilayer_weak_signals(
            &[
                WeakSignalEvent {
                    layer: String::from("entra"),
                    actor_id: String::from("alice"),
                    target_id: String::from("mfa"),
                    event_time_ms: 100_000,
                    risk_points: 70,
                    description: String::from("MFA reset"),
                },
                WeakSignalEvent {
                    layer: String::from("keyvault"),
                    actor_id: String::from("alice"),
                    target_id: String::from("kv-1"),
                    event_time_ms: 120_000,
                    risk_points: 90,
                    description: String::from("secret list burst"),
                },
            ],
            60_000,
            200,
        );
        assert_eq!(chains.len(), 1);
        assert!(chains[0].escalated);
    }

    #[test]
    fn redteam_evasion_tests_sliding_window_future_clock_and_multihop_inv01() {
        // RT-SEC-06: Trailing benign noise event must NOT evict earlier attack burst, and mixed-case actor merges
        let chains = correlate_multilayer_weak_signals(
            &[
                WeakSignalEvent {
                    layer: String::from("entra"),
                    actor_id: String::from("Alice@Example.Invalid"),
                    target_id: String::from("mfa"),
                    event_time_ms: 100_000,
                    risk_points: 90,
                    description: String::from("MFA reset"),
                },
                WeakSignalEvent {
                    layer: String::from("keyvault"),
                    actor_id: String::from("alice@example.invalid"),
                    target_id: String::from("kv-1"),
                    event_time_ms: 110_000,
                    risk_points: 90,
                    description: String::from("KV burst"),
                },
                WeakSignalEvent {
                    layer: String::from("read"),
                    actor_id: String::from("alice@example.invalid"),
                    target_id: String::from("rg"),
                    event_time_ms: 900_000,
                    risk_points: 1,
                    description: String::from("decoy trailing event"),
                },
            ],
            60_000,
            200,
        );
        assert_eq!(chains.len(), 1);

        // RT-SEC-07: Forged future timestamp & non-positive max_silence_ms must alert
        let forged = detect_silent_disappearance(
            &[
                SensorHeartbeatObservation {
                    sensor_id: String::from("s-future"),
                    sensor_kind: String::from("Defender"),
                    last_seen_ms: 500_000,
                    max_silence_ms: 60_000,
                    expected_active: true,
                },
                SensorHeartbeatObservation {
                    sensor_id: String::from("s-zero"),
                    sensor_kind: String::from("Defender"),
                    last_seen_ms: 100_000,
                    max_silence_ms: 0,
                    expected_active: true,
                },
            ],
            100_000,
        );
        assert_eq!(forged.len(), 2);

        // RT-SEC-08: Multi-hop exposure to private Key Vault caught by INV-01
        let mut snap = SubscriptionSecuritySnapshot::new("sub-mh", 1_750_000_000_000);
        let mut internet = SecurityNode::hardened_default(
            "internet",
            SecurityNodeKind::Internet,
            "external.internet",
            "external",
            "Internet",
        );
        internet.is_internet_exposed = true;
        let vm = SecurityNode::hardened_default(
            "vm-1",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg",
            "vm-1",
        );
        let mut kv = SecurityNode::hardened_default(
            "kv-priv",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg",
            "kv-priv",
        );
        kv.is_crown_jewel = true;
        snap.nodes = vec![internet, vm, kv];
        snap.edges = vec![
            SecurityEdge {
                from: String::from("internet"),
                to: String::from("vm-1"),
                relation: SecurityRelation::ExposesToInternet,
                detail: String::from("web"),
                port: Some(443),
                privilege_level: String::from("public"),
            },
            SecurityEdge {
                from: String::from("vm-1"),
                to: String::from("kv-priv"),
                relation: SecurityRelation::CanReadSecret,
                detail: String::from("MI"),
                port: Some(443),
                privilege_level: String::from("reader"),
            },
        ];
        let invs = evaluate_security_invariants(&SecurityInvariantDsl::default(), &snap);
        assert!(invs.iter().any(|r| r.invariant_id == "INV-01" && r.violated));
    }
}
