// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain A: Entra ID Auth Bypass, Token & Session Survival Detectors (`DET-001`..`DET-011`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, is_in_list_ci, make_finding, ExtendedTelemetryBundle,
    ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainAEntraAuth;
const NINETY_MIN_MS: i64 = 90 * 60 * 1_000;
const DAY_MS: i64 = 24 * 3_600 * 1_000;
const TEN_MIN_MS: i64 = 10 * 60 * 1_000;
const WATCH_72H_MS: i64 = 72 * 3_600 * 1_000;
const THIRTY_MIN_MS: i64 = 30 * 60 * 1_000;

#[must_use]
pub fn evaluate_domain_a(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_001_non_cae_survival(bundle, &mut out);
    detect_det_002_mfa_to_legacy(bundle, &mut out);
    detect_det_003_foci_lateral(bundle, &mut out);
    detect_det_004_slow_rt_sliding(bundle, &mut out);
    detect_det_005_ca_exclusion_bypass(bundle, &mut out);
    detect_det_006_named_location_cidr(bundle, &mut out);
    detect_det_007_b2b_guest_mfa(bundle, &mut out);
    detect_det_008_pta_seamless_sso(bundle, &mut out);
    detect_det_009_dormant_hybrid_device(bundle, &mut out);
    detect_det_010_cross_tenant_sync(bundle, &mut out);
    detect_det_011_tap_to_mfa_reg(bundle, &mut out);
    out
}

fn detect_det_001_non_cae_survival(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut rev: BTreeMap<String, i64> = BTreeMap::new();
    for a in &b.m365_audits {
        let op = a.operation.to_ascii_lowercase();
        if op.contains("disable account") || op.contains("reset password") || op.contains("revoke") {
            let k = if a.target_hint.trim().is_empty() { a.actor.to_ascii_lowercase() } else { a.target_hint.to_ascii_lowercase() };
            rev.entry(k).and_modify(|t| *t = (*t).min(a.timestamp_ms)).or_insert(a.timestamp_ms);
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "api_call_with_token" && !attr_bool(&ev.attributes, "cae_capable") {
            if let Some(&rev_ts) = rev.get(&ev.actor.to_ascii_lowercase()) {
                let dt = ev.timestamp_ms - rev_ts;
                if dt > 0 && dt <= NINETY_MIN_MS {
                    out.push(make_finding("DET-001", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, rev_ts, Some(ev.timestamp_ms), false, "Non-CAE API call survived account/session revocation", "계정·세션 회수 후 비-CAE 토큰 생존 호출이 지속되었습니다.", vec![format!("delta_ms={dt}")]));
                }
            }
        }
    }
}

fn detect_det_002_mfa_to_legacy(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut blocks: BTreeMap<String, i64> = BTreeMap::new();
    for s in &b.entra_signins {
        if matches!(s.error_code, Some(50076) | Some(50079)) {
            blocks.entry(s.user_principal_name.to_ascii_lowercase()).and_modify(|t| *t = (*t).min(s.timestamp_ms)).or_insert(s.timestamp_ms);
        }
    }
    for s in &b.entra_signins {
        let cli = s.client_app_used.to_ascii_lowercase();
        let legacy = ["imap", "pop", "smtp", "activesync", "autodiscover"].iter().any(|p| cli.contains(p));
        if legacy && s.error_code == Some(0) && !s.explicit_failure {
            if let Some(&ts) = blocks.get(&s.user_principal_name.to_ascii_lowercase()) {
                if (0..=DAY_MS).contains(&(s.timestamp_ms - ts)) {
                    out.push(make_finding("DET-002", DOM, AttackPathSeverity::Critical, &["T1078.004"], &s.user_principal_name, &s.client_app_used, "", ts, Some(s.timestamp_ms), false, "Legacy protocol downgrade succeeded within 24h after MFA block", "MFA 차단 24시간 내 레거시 프로토콜 다운그레이드 로그인이 성공했습니다.", vec![format!("client={}", s.client_app_used)]));
                }
            }
        }
    }
}

fn detect_det_003_foci_lateral(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut low: BTreeMap<String, i64> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "foci_token_exchange" && attr(&ev.attributes, "app_tier").eq_ignore_ascii_case("low_risk_1p") {
            let k = format!("{}:{}", ev.actor.to_ascii_lowercase(), attr(&ev.attributes, "session_id"));
            low.entry(k).and_modify(|t| *t = (*t).min(ev.timestamp_ms)).or_insert(ev.timestamp_ms);
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "foci_token_exchange" && attr(&ev.attributes, "app_tier").eq_ignore_ascii_case("high_priv_arm_graph") {
            let k = format!("{}:{}", ev.actor.to_ascii_lowercase(), attr(&ev.attributes, "session_id"));
            if let Some(&ts) = low.get(&k) {
                if (0..=TEN_MIN_MS).contains(&(ev.timestamp_ms - ts)) {
                    out.push(make_finding("DET-003", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, ts, Some(ev.timestamp_ms), false, "FOCI shared refresh token laterally exchanged to ARM/Graph", "저위험 1P 앱 세션의 FOCI Refresh Token이 ARM/Graph 고권한 토큰으로 횡적 교환되었습니다.", vec![format!("session={}", attr(&ev.attributes, "session_id"))]));
                }
            }
        }
    }
}

fn detect_det_004_slow_rt_sliding(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "non_interactive_rt_refresh" && attr_bool(&ev.attributes, "anomalous_asn") {
            by_actor.entry(ev.actor.to_ascii_lowercase()).or_default().push((ev.timestamp_ms, ev.target_resource.clone()));
        }
    }
    for (actor, mut rows) in by_actor {
        rows.sort_by_key(|r| r.0);
        if rows.len() >= 2 && rows.windows(2).any(|w| w[1].0 - w[0].0 > WATCH_72H_MS) {
            out.push(make_finding("DET-004", DOM, AttackPathSeverity::High, &["T1528"], actor, &rows[rows.len() - 1].1, "", rows[0].0, Some(rows[rows.len() - 1].0), false, "Low-frequency sliding refresh token persistence (>72h cadence)", "72시간 감시창을 회피하는 비정상 ASN 저빈도 슬라이딩 Refresh Token 갱신이 탐지되었습니다.", vec![format!("count={}", rows.len())]));
        }
    }
}

fn detect_det_005_ca_exclusion_bypass(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut added: BTreeMap<String, i64> = BTreeMap::new();
    for a in &b.m365_audits {
        if a.operation.to_ascii_lowercase().contains("add member to group")
            && (is_in_list_ci(&b.ca_exclusion_groups, &a.target_hint)
                || a.target_hint.to_ascii_lowercase().contains("ca-excl")
                || a.modified_properties_summary.to_ascii_lowercase().contains("ca-excl"))
        {
            // Prefer explicit member UPN in `secret_display_name` or `modified_properties_summary`;
            // avoid attributing to the admin actor unless no distinct member token was recorded.
            let candidate_member = if !a.secret_display_name.trim().is_empty() {
                a.secret_display_name.trim().to_ascii_lowercase()
            } else if a.target_hint.contains('@') {
                a.target_hint.trim().to_ascii_lowercase()
            } else if let Some(upn) = a
                .modified_properties_summary
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '=' | '"' | '\''))
                .find(|tok| tok.contains('@') && tok.len() >= 5)
            {
                upn.to_ascii_lowercase()
            } else {
                a.actor.to_ascii_lowercase()
            };
            added.insert(candidate_member, a.timestamp_ms);
        }
    }
    for s in &b.entra_signins {
        if s.error_code == Some(0) && s.authentication_requirement.to_ascii_lowercase().contains("singlefactor") {
            if let Some(&ts) = added.get(&s.user_principal_name.to_ascii_lowercase()) {
                if (0..=DAY_MS).contains(&(s.timestamp_ms - ts)) {
                    out.push(make_finding("DET-005", DOM, AttackPathSeverity::Critical, &["T1556"], &s.user_principal_name, "ca-exclusion-group", "", ts, Some(s.timestamp_ms), false, "Account added to CA exclusion group then logged in singleFactor", "조건부 액세스 제외 그룹 편입 직후 단일요소 우회 로그인이 발생했습니다.", vec![format!("ip={}", s.ip_address)]));
                }
            }
        }
    }
}

fn detect_det_006_named_location_cidr(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut cidrs = BTreeSet::new();
    let mut min_ts = None;
    for ev in &b.runtime_events {
        if ev.event_type == "ca_named_location_update" && !attr_bool(&ev.attributes, "approved_corp_cidr") {
            let cidr = attr(&ev.attributes, "added_cidr");
            if !cidr.is_empty() {
                cidrs.insert(cidr.to_string());
                min_ts = Some(min_ts.map_or(ev.timestamp_ms, |t: i64| t.min(ev.timestamp_ms)));
            }
        }
    }
    if let Some(ts) = min_ts {
        out.push(make_finding("DET-006", DOM, AttackPathSeverity::Critical, &["T1556"], "ca-named-location-actor", "entra/namedLocations", "", ts, None, false, "Unapproved CIDR injected into Conditional Access Named Locations", "조건부 액세스 Named Location에 비승인 외부 CIDR이 삽입되었습니다.", cidrs.into_iter().collect()));
    }
}

fn detect_det_007_b2b_guest_mfa(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "b2b_guest_arm_access"
            && attr_bool(&ev.attributes, "home_tenant_mfa_trusted")
            && !is_in_list_ci(&b.trusted_tenants, attr(&ev.attributes, "home_tenant_id"))
        {
            out.push(make_finding("DET-007", DOM, AttackPathSeverity::High, &["T1199"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "B2B Guest accessed ARM trusting untrusted home-tenant MFA claim", "미신뢰 외부 홈 테넌트 MFA 클레임을 신뢰하는 B2B Guest가 ARM에 접근했습니다.", vec![format!("home_tenant={}", attr(&ev.attributes, "home_tenant_id"))]));
        }
    }
}

fn detect_det_008_pta_seamless_sso(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        let pta = ev.event_type == "pta_agent_register" && !attr_bool(&ev.attributes, "approved_host");
        let sso = ev.event_type == "seamless_sso_kerberos_anomaly" && attr(&ev.attributes, "account").eq_ignore_ascii_case("AZUREADSSOACC");
        if pta || sso {
            out.push(make_finding("DET-008", DOM, AttackPathSeverity::Critical, &["T1556.007"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "PTA agent or Seamless SSO AZUREADSSOACC forgery anomaly", "PTA 에이전트 또는 Seamless SSO(AZUREADSSOACC) 키 위조 이상이 탐지되었습니다.", vec![format!("event={}", ev.event_type)]));
        }
    }
}

fn detect_det_009_dormant_hybrid_device(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "device_compliant_signin"
            && attr_i64(&ev.attributes, "dormant_days").unwrap_or(0) >= 90
            && attr_bool(&ev.attributes, "new_asn_or_os_fingerprint")
        {
            out.push(make_finding("DET-009", DOM, AttackPathSeverity::High, &["T1078.004"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Dormant Hybrid Join device resurrected on novel ASN/OS", "90일 이상 휴면 Hybrid Join 디바이스가 신규 ASN/OS에서 부활했습니다.", vec![format!("device={}", ev.target_resource)]));
        }
    }
}

fn detect_det_010_cross_tenant_sync(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if matches!(ev.event_type.as_str(), "cross_tenant_sync_update" | "b2b_direct_connect_update")
            && !is_in_list_ci(&b.trusted_tenants, attr(&ev.attributes, "partner_tenant_id"))
        {
            out.push(make_finding("DET-010", DOM, AttackPathSeverity::Critical, &["T1098"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Cross-Tenant Sync or B2B Direct Connect tampered for untrusted tenant", "미승인 외부 테넌트 대상으로 Cross-Tenant Sync/B2B Direct Connect가 변조되었습니다.", vec![format!("partner={}", attr(&ev.attributes, "partner_tenant_id"))]));
        }
    }
}

fn detect_det_011_tap_to_mfa_reg(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut tap: BTreeMap<String, i64> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "tap_issued" {
            let t = attr(&ev.attributes, "target_user").to_ascii_lowercase();
            if !t.is_empty() {
                tap.insert(t, ev.timestamp_ms);
            }
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "mfa_method_registered" {
            if let Some(&ts) = tap.get(&ev.actor.to_ascii_lowercase()) {
                if (0..=THIRTY_MIN_MS).contains(&(ev.timestamp_ms - ts)) {
                    out.push(make_finding("DET-011", DOM, AttackPathSeverity::Critical, &["T1098.005"], &ev.actor, &ev.target_resource, &ev.subscription_id, ts, Some(ev.timestamp_ms), false, "TAP issuance chained into MFA device registration within 30m", "TAP 발급 30분 내 영구 MFA 수단이 등록되었습니다.", vec![format!("delta_ms={}", ev.timestamp_ms - ts)]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::{EntraSignInRecord, M365AuditRecord};
    use crate::subscription_security_shield::extended_threats::types::ExtendedRuntimeEvent;

    fn ev(t: &str, actor: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs {
            attributes.insert((*k).to_string(), (*v).to_string());
        }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: actor.to_string(), target_resource: "res-a".to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_a_fires_all_11_detectors_and_stays_clean_on_empty() {
        let clean = evaluate_domain_a(&ExtendedTelemetryBundle::default());
        assert!(clean.is_empty());

        let base = 1_760_000_000_000_i64;
        let b = ExtendedTelemetryBundle {
            now_ms: base + 10_000,
            ca_exclusion_groups: vec!["grp-ca-excl".to_string()],
            m365_audits: vec![
                M365AuditRecord { timestamp_ms: base, actor: "admin@example.invalid".to_string(), operation: "Disable account".to_string(), target_hint: "u1@example.invalid".to_string(), ..Default::default() },
                M365AuditRecord { timestamp_ms: base, actor: "admin@example.invalid".to_string(), operation: "Add member to group".to_string(), target_hint: "grp-ca-excl".to_string(), secret_display_name: "u5@example.invalid".to_string(), ..Default::default() },
            ],
            entra_signins: vec![
                EntraSignInRecord { timestamp_ms: base, user_principal_name: "u2@example.invalid".to_string(), error_code: Some(50076), ..Default::default() },
                EntraSignInRecord { timestamp_ms: base + 60_000, user_principal_name: "u2@example.invalid".to_string(), error_code: Some(0), client_app_used: "IMAP4".to_string(), ..Default::default() },
                EntraSignInRecord { timestamp_ms: base + 30_000, user_principal_name: "u5@example.invalid".to_string(), error_code: Some(0), authentication_requirement: "singleFactorAuthentication".to_string(), ..Default::default() },
            ],
            runtime_events: vec![
                ev("api_call_with_token", "u1@example.invalid", base + 120_000, &[("cae_capable", "false")]),
                ev("foci_token_exchange", "u3@example.invalid", base, &[("session_id", "s1"), ("app_tier", "low_risk_1p")]),
                ev("foci_token_exchange", "u3@example.invalid", base + 10_000, &[("session_id", "s1"), ("app_tier", "high_priv_arm_graph")]),
                ev("non_interactive_rt_refresh", "u4@example.invalid", base, &[("anomalous_asn", "true")]),
                ev("non_interactive_rt_refresh", "u4@example.invalid", base + WATCH_72H_MS + 60_000, &[("anomalous_asn", "true")]),
                ev("ca_named_location_update", "admin@example.invalid", base, &[("approved_corp_cidr", "false"), ("added_cidr", "198.51.100.0/24")]),
                ev("b2b_guest_arm_access", "guest@example.invalid", base, &[("home_tenant_mfa_trusted", "true"), ("home_tenant_id", "ext-tenant")]),
                ev("pta_agent_register", "rogue-host", base, &[("approved_host", "false")]),
                ev("device_compliant_signin", "u9@example.invalid", base, &[("dormant_days", "120"), ("new_asn_or_os_fingerprint", "true")]),
                ev("cross_tenant_sync_update", "admin@example.invalid", base, &[("partner_tenant_id", "ext-tenant")]),
                ev("tap_issued", "admin@example.invalid", base, &[("target_user", "u11@example.invalid")]),
                ev("mfa_method_registered", "u11@example.invalid", base + 60_000, &[]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_a(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 1..=11 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
