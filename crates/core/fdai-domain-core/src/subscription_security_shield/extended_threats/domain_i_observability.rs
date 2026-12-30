// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain I: Observability Blinding, Audit Tampering & Dataplane Blindspot Detectors (`DET-089`..`DET-099`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, is_in_list_ci, make_finding, ExtendedResourceSnapshot,
    ExtendedRuntimeEvent, ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainIObservabilityBlinding;
const FIFTEEN_MIN_MS: i64 = 15 * 60 * 1_000;
const SEVEN_DAYS_MS: i64 = 7 * 24 * 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_i(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_096_change_window_camouflage(bundle, &mut out);
    detect_det_097_batch_or_slow_sprawl(bundle, &mut out);
    for snap in &bundle.resource_snapshots {
        check_det_094_heartbeat_snap(bundle.now_ms, snap, &mut out);
        check_det_099_dataplane_blindspot(bundle.now_ms, snap, &mut out);
    }
    for ev in &bundle.runtime_events {
        match ev.event_type.as_str() {
            "diagnostic_setting_updated" => {
                check_det_089(ev, &mut out);
                check_det_093(bundle, ev, &mut out);
                check_det_095(bundle, ev, &mut out);
            }
            "dcr_transform_kql_updated" => check_det_090(ev, &mut out),
            "alert_or_sentinel_rule_mutated" => check_det_091(ev, &mut out),
            "la_retention_or_purge" => check_det_092(ev, &mut out),
            "security_agent_extension_deleted" => check_det_094_ext(ev, &mut out),
            "defender_pricing_updated" => check_det_098(ev, &mut out),
            _ => {}
        }
    }
    out
}

fn check_det_089(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "security_category_disabled") {
        out.push(make_finding("DET-089", DOM, AttackPathSeverity::Critical, &["T1562.008"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Partial diagnostic blinding disabled Audit/RequestResponse log categories", "진단 설정에서 Audit/RequestResponse 보안 로그 카테고리만 선택 해제된 부분 맹목화가 탐지되었습니다.", vec![format!("disabled={}", attr(&ev.attributes, "disabled_categories"))]));
    }
}

fn check_det_090(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let kql = attr(&ev.attributes, "transform_kql").to_ascii_lowercase();
    let selective_drop = kql.contains("where") && (kql.contains("!=") || kql.contains("!in") || kql.contains("notcontains"));
    if selective_drop {
        out.push(make_finding("DET-090", DOM, AttackPathSeverity::Critical, &["T1562.008"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "DCR transformKql selectively drops actor/IP/operation audit rows", "Log Analytics DCR transformKql에 특정 주체·IP·작업을 삭제하는 선택적 로그 은폐 필터가 삽입되었습니다.", vec![format!("kql={kql}")]));
    }
}

fn check_det_091(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "rule_disabled") || attr_bool(&ev.attributes, "auto_close_benign_added") {
        out.push(make_finding("DET-091", DOM, AttackPathSeverity::Critical, &["T1562.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Alert/Sentinel detection disabled or auto-close BenignPositive inserted", "경보·Sentinel 탐지 규칙이 비활성화되거나 자동 오탐 종결(Auto-Close) 규칙이 삽입되었습니다.", vec![format!("rule={}", ev.target_resource)]));
    }
}

fn check_det_092(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let ret_days = attr_i64(&ev.attributes, "new_retention_days").unwrap_or(90);
    let purged = attr_bool(&ev.attributes, "purge_api_called");
    if purged || ret_days < 30 {
        out.push(make_finding("DET-092", DOM, AttackPathSeverity::Critical, &["T1070"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Log Analytics retention shortened (<30d) or workspace purge executed", "Log Analytics 보존 기간이 30일 미만으로 단축되거나 테이블 purge API가 실행되었습니다.", vec![format!("retention_days={ret_days}"), format!("purged={purged}")]));
    }
}

fn check_det_093(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let dst_sub = attr(&ev.attributes, "destination_subscription");
    if !dst_sub.is_empty() && !is_in_list_ci(&b.owned_subscriptions, dst_sub) {
        out.push(make_finding("DET-093", DOM, AttackPathSeverity::Critical, &["T1562.008"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Diagnostic settings destination diverted to unowned external subscription", "진단 설정 로그 전송 대상이 미등록 외부 구독으로 우회 변경되었습니다.", vec![format!("dst_sub={dst_sub}")]));
    }
}

fn check_det_094_ext(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let ext = attr(&ev.attributes, "extension_name").to_ascii_lowercase();
    if ext.contains("azuremonitor") || ext.contains("mde") || ext.contains("defender") {
        out.push(make_finding("DET-094", DOM, AttackPathSeverity::Critical, &["T1562.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Security telemetry agent (AMA/MDE) extension deleted", "AMA/MDE 보안 텔레메트리 확장 프로그램이 제거되어 관측 공백이 발생했습니다.", vec![format!("extension={ext}")]));
    }
}

fn check_det_094_heartbeat_snap(now_ms: i64, snap: &ExtendedResourceSnapshot, out: &mut Vec<ExtendedThreatFinding>) {
    if let Some(hb) = snap.last_heartbeat_ms {
        if now_ms - hb > FIFTEEN_MIN_MS && attr_bool(&snap.properties, "requires_security_agent") {
            out.push(make_finding("DET-094", DOM, AttackPathSeverity::High, &["T1562.001"], "heartbeat-watchdog", &snap.resource_id, &snap.subscription_id, hb, Some(now_ms), true, "Security telemetry agent heartbeat silent for >15 minutes", "보안 에이전트 하트비트가 15분 이상 소실되어 관측 공백으로 격상되었습니다.", vec![format!("silent_ms={}", now_ms - hb)]));
        }
    }
}

fn check_det_095(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let ws = attr(&ev.attributes, "workspace_id");
    if !ws.is_empty() && !b.approved_la_workspaces.is_empty() && !is_in_list_ci(&b.approved_la_workspaces, ws) {
        out.push(make_finding("DET-095", DOM, AttackPathSeverity::High, &["T1562.008"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Logs fragmented to unmonitored temporary Log Analytics workspace", "중앙 보안 Log Analytics가 아닌 미감시 임시 워크스페이스로 로그가 파편화 라우팅되었습니다.", vec![format!("workspace={ws}")]));
    }
}

fn detect_det_096_change_window_camouflage(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for a in &b.arm_activities {
        for w in &b.change_windows {
            if a.timestamp_ms >= w.start_ms && a.timestamp_ms <= w.end_ms {
                let res_lc = a.resource_id.to_ascii_lowercase();
                let rg_ok = w.allowed_resource_groups.is_empty() || w.allowed_resource_groups.iter().any(|rg| res_lc.contains(&rg.to_ascii_lowercase()));
                let actor_ok = w.allowed_actors.is_empty() || is_in_list_ci(&w.allowed_actors, &a.caller);
                if !rg_ok || !actor_ok {
                    out.push(make_finding("DET-096", DOM, AttackPathSeverity::Critical, &["T1036"], &a.caller, &a.resource_id, &a.subscription_id, a.timestamp_ms, None, false, "Out-of-scope mutation camouflaged inside active Change Window", "정상 변경 창 시간대에 허용 범위(RG·행위자) 밖 리소스를 변조하는 위장 공격이 탐지되었습니다.", vec![format!("window={}", w.window_id)]));
                    break;
                }
            }
        }
    }
}

fn detect_det_097_batch_or_slow_sprawl(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "arm_batch_write" && attr_u64(&ev.attributes, "sub_requests").unwrap_or(0) >= 10 {
            out.push(make_finding("DET-097", DOM, AttackPathSeverity::High, &["T1496"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "ARM /$batch bulk mutation evading single-event burst counters", "ARM /$batch 대량 쓰기 API로 단일 이벤트 임계치를 우회하는 패턴이 탐지되었습니다.", vec![format!("sub_requests={}", attr(&ev.attributes, "sub_requests"))]));
        }
    }
    let mut ai_writes: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("cognitiveservices/accounts/write") {
            ai_writes.entry(a.caller.to_ascii_lowercase()).or_default().push(a.timestamp_ms);
        }
    }
    for (actor, mut ts) in ai_writes {
        ts.sort_unstable();
        let mut left = 0usize;
        for right in 0..ts.len() {
            while ts[right] - ts[left] > SEVEN_DAYS_MS { left += 1; }
            if right - left + 1 >= 6 && ts[right] - ts[left] > 24 * 3_600 * 1_000 {
                out.push(make_finding("DET-097", DOM, AttackPathSeverity::High, &["T1496"], actor, "7d-low-and-slow-ai-sprawl", "", ts[left], Some(ts[right]), false, "7-day low-and-slow AI resource sprawl evading 24h burst threshold", "24시간 버스트 임계치를 회피하는 7일 저속 점진 AI 리소스 생성 패턴이 탐지되었습니다.", vec![format!("count={}", right - left + 1)]));
                break;
            }
        }
    }
}

fn check_det_098(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr(&ev.attributes, "new_pricing_tier").eq_ignore_ascii_case("Free") {
        out.push(make_finding("DET-098", DOM, AttackPathSeverity::Critical, &["T1562.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Defender for Cloud pricing downgraded to Free tier", "Defender for Cloud 보안 요금제가 Standard에서 Free로 다운그레이드되었습니다.", vec![format!("bundle={}", ev.target_resource)]));
    }
}

fn check_det_099_dataplane_blindspot(now_ms: i64, snap: &ExtendedResourceSnapshot, out: &mut Vec<ExtendedThreatFinding>) {
    let rt = snap.resource_type.to_ascii_lowercase();
    let sensitive = rt.contains("storage/storageaccounts") || rt.contains("keyvault/vaults") || rt.contains("sql/servers");
    if sensitive && !snap.diagnostics_enabled && attr_bool(&snap.properties, "control_plane_access_observed") {
        out.push(make_finding("DET-099", DOM, AttackPathSeverity::High, &["T1562.008"], "dataplane-blindspot", &snap.resource_id, &snap.subscription_id, now_ms, None, true, "Storage/KeyVault/SQL lacks dataplane diagnostics despite control-plane access", "제어면 접근이 관측된 Storage/KeyVault/SQL에 데이터플레인 진단 설정이 누락되어 관측 공백으로 격상되었습니다.", vec![format!("resource={}", snap.resource_id)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use crate::subscription_security_shield::ArmActivityRecord;
    use crate::subscription_security_shield::extended_threats::types::ExtendedChangeWindow;

    fn ev(t: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "u@example.invalid".to_string(), target_resource: "obs-i".to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_i_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_i(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let mut dp = BTreeMap::new();
        dp.insert("control_plane_access_observed".to_string(), "true".to_string());
        let b = ExtendedTelemetryBundle {
            now_ms: base + 3_600_000,
            owned_subscriptions: vec!["sub-owned".to_string()],
            approved_la_workspaces: vec!["la-central".to_string()],
            change_windows: vec![ExtendedChangeWindow { window_id: "cw-1".to_string(), start_ms: base, end_ms: base + 7_200_000, allowed_resource_groups: vec!["rg-approved".to_string()], allowed_actors: vec!["ci@example.invalid".to_string()], allowed_resource_types: vec![] }],
            arm_activities: vec![ArmActivityRecord { timestamp_ms: base + 60_000, caller: "rogue@example.invalid".to_string(), operation: "Microsoft.Network/nsg/write".to_string(), resource_id: "/subscriptions/sub-owned/resourceGroups/rg-prod/providers/Microsoft.Network/nsg/n1".to_string(), ..Default::default() }],
            resource_snapshots: vec![ExtendedResourceSnapshot { resource_type: "Microsoft.KeyVault/vaults".to_string(), resource_id: "kv-99".to_string(), diagnostics_enabled: false, properties: dp, ..Default::default() }],
            runtime_events: vec![
                ev("diagnostic_setting_updated", base, &[("security_category_disabled", "true"), ("disabled_categories", "Audit"), ("destination_subscription", "sub-ext"), ("workspace_id", "la-rogue")]),
                ev("dcr_transform_kql_updated", base, &[("transform_kql", "source | where Caller != 'rogue@example.invalid'")]),
                ev("alert_or_sentinel_rule_mutated", base, &[("auto_close_benign_added", "true")]),
                ev("la_retention_or_purge", base, &[("purge_api_called", "true")]),
                ev("security_agent_extension_deleted", base, &[("extension_name", "AzureMonitorLinuxAgent")]),
                ev("arm_batch_write", base, &[("sub_requests", "15")]),
                ev("defender_pricing_updated", base, &[("new_pricing_tier", "Free")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_i(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 89..=99 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
