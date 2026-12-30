// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain N (`AP-30`, `DET-144`..`DET-148`): Autonomous Control-Plane & Telemetry Safety Guards.
//! Pure-Rust, zero-I/O, zero-serde deterministic detectors securing FDAI's autonomous loop itself.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, make_finding, ExtendedTelemetryBundle, ExtendedThreatDomain,
    ExtendedThreatFinding,
};

const THIRTY_MIN_MS: i64 = 30 * 60 * 1_000;
const DOMAIN: ExtendedThreatDomain = ExtendedThreatDomain::DomainNAutonomySafety;

#[must_use]
pub fn evaluate_domain_n(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_144_remediation_flapping_dos(bundle, &mut out);
    detect_det_145_hil_approval_fatigue_flood(bundle, &mut out);
    detect_det_146_agent_confused_deputy(bundle, &mut out);
    detect_det_147_agent_cross_tenant_leak(bundle, &mut out);
    detect_det_148_ingestion_lag_blindspot(bundle, &mut out);
    out
}

fn detect_det_144_remediation_flapping_dos(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut by_target: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "auto_remediation_attempt") {
        if !ev.target_resource.is_empty() {
            by_target
                .entry(ev.target_resource.clone())
                .or_default()
                .push((ev.timestamp_ms, ev.subscription_id.clone()));
        }
    }
    for (target, mut items) in by_target {
        items.sort_by_key(|(ts, _)| *ts);
        let mut best: Option<(i64, i64, usize, String)> = None;
        for i in 0..items.len() {
            let start = items[i].0;
            let mut cnt = 0usize;
            let mut end = start;
            for (ts, _) in items.iter().skip(i) {
                if ts.saturating_sub(start) <= THIRTY_MIN_MS {
                    cnt += 1;
                    end = *ts;
                } else {
                    break;
                }
            }
            if cnt >= 4 && best.as_ref().map_or(true, |b| cnt > b.2) {
                best = Some((start, end, cnt, items[i].1.clone()));
            }
        }
        if let Some((start, end, cnt, sub)) = best {
            out.push(make_finding(
                "DET-144", DOMAIN, AttackPathSeverity::High, &["T1499"], "autonomy-flapping-guard",
                target, sub, start, Some(end), false,
                format!("Auto-remediation flapping DoS: {cnt} oscillating actions on same target in 30m"),
                format!("동일 리소스에 30분 내 {cnt}회 자율 복구 진동(Flapping DoS)이 감지되어 자동 정지가 필요합니다."),
                vec![format!("remediation_oscillations_30m={cnt}")],
            ));
        }
    }
}

fn detect_det_145_hil_approval_fatigue_flood(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut low_ts: Vec<i64> = Vec::new();
    let mut high_risk_events = Vec::new();
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "hil_approval_request") {
        let risk = attr(&ev.attributes, "risk_class").to_ascii_lowercase();
        if matches!(risk.as_str(), "a3" | "a4" | "high" | "critical" | "destructive") {
            high_risk_events.push(ev);
        } else {
            low_ts.push(ev.timestamp_ms);
        }
    }
    for ev in high_risk_events {
        let nearby_low = low_ts
            .iter()
            .filter(|&&ts| ev.timestamp_ms.abs_diff(ts) <= THIRTY_MIN_MS as u64)
            .count();
        if nearby_low >= 10 {
            out.push(make_finding(
                "DET-145", DOMAIN, AttackPathSeverity::Critical, &["T1036", "T1499"], &ev.actor,
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("HIL approval fatigue flood: high-risk request concealed inside {nearby_low} low-risk approvals within 30m"),
                format!("30분 창 내 저위험 승인 요청 {nearby_low}건 홍수 속에 고위험·파괴적 승인 요청이 은닉되었습니다."),
                vec![format!("low_risk_flood_30m={nearby_low}")],
            ));
            break;
        }
    }
}

fn detect_det_146_agent_confused_deputy(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "agent_delegated_action") {
        if attr_bool(&ev.attributes, "caller_out_of_rbac_scope")
            && attr_bool(&ev.attributes, "executed_via_agent_mi")
        {
            out.push(make_finding(
                "DET-146", DOMAIN, AttackPathSeverity::Critical, &["T1078.004", "T1098"], &ev.actor,
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                "Agent Confused Deputy: caller outside target RBAC scope attempted write via Agent MI",
                "호출자 RBAC 범위 밖의 구독·리소스에 대해 에이전트 MI 권한으로 월권 대리 실행 시도가 감지되었습니다.",
                vec!["caller_out_of_rbac_scope=true".into(), "executed_via_agent_mi=true".into()],
            ));
        }
    }
}

fn detect_det_147_agent_cross_tenant_leak(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "agent_context_boundary") {
        let req_tenant = attr(&ev.attributes, "requester_tenant_or_sub");
        let leaked_tenant = attr(&ev.attributes, "observed_response_tenant_or_sub");
        if !req_tenant.is_empty()
            && !leaked_tenant.is_empty()
            && !req_tenant.eq_ignore_ascii_case(leaked_tenant)
        {
            out.push(make_finding(
                "DET-147", DOMAIN, AttackPathSeverity::Critical, &["T1530"], &ev.actor,
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Agent session cross-tenant context leak ({req_tenant} observed {leaked_tenant})"),
                format!("에이전트 세션 경계 붕괴로 타 테넌트/구독({leaked_tenant}) 컨텍스트 노출이 감지되었습니다."),
                vec![format!("requester={req_tenant}"), format!("leaked={leaked_tenant}")],
            ));
        }
    }
}

fn detect_det_148_ingestion_lag_blindspot(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "telemetry_ingestion_lag") {
        let lag_ms = attr_i64(&ev.attributes, "recorded_minus_event_ms")
            .or_else(|| attr_u64(&ev.attributes, "lag_seconds").map(|s| (s as i64).saturating_mul(1_000)))
            .unwrap_or(0);
        if lag_ms >= THIRTY_MIN_MS {
            out.push(make_finding(
                "DET-148", DOMAIN, AttackPathSeverity::High, &["T1562.008"], "telemetry-clock-guard",
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true,
                format!("Telemetry ingestion lag blindspot: event-to-recorded delay {}m >= 30m", lag_ms / 60_000),
                format!("Event Time 대비 Recorded Time 수집 지연({}분 >= 30분)으로 실시간 탐지 공백이 발생했습니다.", lag_ms / 60_000),
                vec![format!("ingestion_lag_ms={lag_ms}")],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_domain_n;
    use crate::subscription_security_shield::extended_threats::types::{
        ExtendedRuntimeEvent, ExtendedTelemetryBundle,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn domain_n_empty_bundle_has_zero_false_positives() {
        assert!(evaluate_domain_n(&ExtendedTelemetryBundle::default()).is_empty());
    }

    #[test]
    fn domain_n_detects_all_5_autonomy_safety_guards() {
        let mut b = ExtendedTelemetryBundle { now_ms: 1_700_000_000_000, ..Default::default() };
        for i in 0..4 {
            b.runtime_events.push(ExtendedRuntimeEvent {
                event_type: "auto_remediation_attempt".into(), target_resource: "/sub/nsg1".into(),
                subscription_id: "s1".into(), timestamp_ms: 1_000 + i * 60_000, ..Default::default()
            });
        }
        for i in 0..10 {
            b.runtime_events.push(ExtendedRuntimeEvent {
                event_type: "hil_approval_request".into(), actor: "spammer".into(),
                target_resource: format!("/sub/tag-{i}"), subscription_id: "s1".into(),
                timestamp_ms: 10_000 + i * 100,
                attributes: BTreeMap::from([("risk_class".into(), "low".into())]), ..Default::default()
            });
        }
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "hil_approval_request".into(), actor: "spammer".into(),
            target_resource: "/sub/kv-prod".into(), subscription_id: "s1".into(), timestamp_ms: 12_000,
            attributes: BTreeMap::from([("risk_class".into(), "destructive".into())]), ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "agent_delegated_action".into(), actor: "lowpriv@contoso.test".into(),
            target_resource: "/sub/prod-db".into(), subscription_id: "s1".into(), timestamp_ms: 20_000,
            attributes: BTreeMap::from([
                ("caller_out_of_rbac_scope".into(), "true".into()),
                ("executed_via_agent_mi".into(), "true".into()),
            ]),
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "agent_context_boundary".into(), actor: "agent-deck".into(),
            target_resource: "session-42".into(), subscription_id: "s1".into(), timestamp_ms: 30_000,
            attributes: BTreeMap::from([
                ("requester_tenant_or_sub".into(), "sub-a".into()),
                ("observed_response_tenant_or_sub".into(), "sub-b".into()),
            ]),
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "telemetry_ingestion_lag".into(), target_resource: "la-prod".into(),
            subscription_id: "s1".into(), timestamp_ms: 40_000,
            attributes: BTreeMap::from([("lag_seconds".into(), "2400".into())]), ..Default::default()
        });
        let findings = evaluate_domain_n(&b);
        let ids: BTreeSet<String> = findings.iter().map(|f| f.detector_id.clone()).collect();
        for n in 144..=148 {
            assert!(ids.contains(&format!("DET-{n}")), "missing DET-{n}: {ids:?}");
        }
        assert!(findings.iter().any(|f| f.detector_id == "DET-148" && f.is_observability_blindspot));
    }

    #[test]
    fn domain_n_hardening_spaced_low_risk_approvals_do_not_false_positive() {
        let mut b = ExtendedTelemetryBundle { now_ms: 1_700_000_000_000, ..Default::default() };
        for i in 0..15 {
            b.runtime_events.push(ExtendedRuntimeEvent {
                event_type: "hil_approval_request".into(), actor: "ops".into(),
                target_resource: format!("/sub/tag-{i}"), subscription_id: "s1".into(),
                timestamp_ms: 1_000 + i * 86_400_000, // 1 per day across 15 days
                attributes: BTreeMap::from([("risk_class".into(), "low".into())]), ..Default::default()
            });
        }
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "hil_approval_request".into(), actor: "ops".into(),
            target_resource: "/sub/kv-prod".into(), subscription_id: "s1".into(),
            timestamp_ms: 1_000 + 20 * 86_400_000,
            attributes: BTreeMap::from([("risk_class".into(), "high".into())]), ..Default::default()
        });
        assert!(evaluate_domain_n(&b).is_empty());
    }
}
