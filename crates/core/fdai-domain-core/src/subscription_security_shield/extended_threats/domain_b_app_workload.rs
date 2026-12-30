// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain B: Entra App, Service Principal, Managed Identity & WIF Detectors (`DET-012`..`DET-022`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, make_finding, ExtendedTelemetryBundle,
    ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainBAppWorkload;
const FORTY_FIVE_MIN_MS: i64 = 45 * 60 * 1_000;
const DAY_MS: i64 = 24 * 3_600 * 1_000;
const ONE_HOUR_MS: i64 = 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_b(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_012_ephemeral_x509(bundle, &mut out);
    detect_det_013_multitenant_backdoor(bundle, &mut out);
    detect_det_014_owner_to_cred(bundle, &mut out);
    detect_det_015_permissive_fic(bundle, &mut out);
    detect_det_016_system_mi_pivot(bundle, &mut out);
    detect_det_017_uami_temp_compute(bundle, &mut out);
    detect_det_018_first_party_enum(bundle, &mut out);
    detect_det_019_dormant_sp_revival(bundle, &mut out);
    detect_det_020_graph_self_escalation(bundle, &mut out);
    detect_det_021_redirect_uri_hijack(bundle, &mut out);
    detect_det_022_token_lifetime_extend(bundle, &mut out);
    out
}

fn detect_det_012_ephemeral_x509(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut adds: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "app_x509_cert_added" {
            adds.insert(ev.target_resource.to_ascii_lowercase(), (ev.timestamp_ms, ev.actor.clone()));
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "app_x509_cert_removed" {
            if let Some(&(ts, ref actor)) = adds.get(&ev.target_resource.to_ascii_lowercase()) {
                let dt = ev.timestamp_ms - ts;
                if (0..=FORTY_FIVE_MIN_MS).contains(&dt) {
                    out.push(make_finding("DET-012", DOM, AttackPathSeverity::Critical, &["T1098.001"], actor, &ev.target_resource, &ev.subscription_id, ts, Some(ev.timestamp_ms), false, "Ephemeral X.509 certificate added and deleted within 45m", "Entra 앱 X.509 인증서가 45분 이내 단명 생성·삭제되었습니다.", vec![format!("lifetime_secs={}", dt / 1_000)]));
                }
            }
        }
    }
}

fn detect_det_013_multitenant_backdoor(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "app_audience_changed"
            && attr(&ev.attributes, "new_sign_in_audience").eq_ignore_ascii_case("AzureADMultipleOrgs")
            && !attr_bool(&ev.attributes, "approved_multi_tenant")
        {
            out.push(make_finding("DET-013", DOM, AttackPathSeverity::Critical, &["T1098"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Single-tenant app switched to AzureADMultipleOrgs", "단일 테넌트 앱이 비승인 Multi-Tenant(AzureADMultipleOrgs)로 전환되었습니다.", vec![format!("app={}", ev.target_resource)]));
        }
    }
}

fn detect_det_014_owner_to_cred(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut owners: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "app_owner_added" && !attr_bool(&ev.attributes, "approved_owner") {
            owners.insert(ev.target_resource.to_ascii_lowercase(), (ev.timestamp_ms, ev.actor.clone()));
        }
    }
    for ev in &b.runtime_events {
        if matches!(ev.event_type.as_str(), "app_secret_added" | "app_x509_cert_added" | "app_fic_added") {
            if let Some(&(ts, ref actor)) = owners.get(&ev.target_resource.to_ascii_lowercase()) {
                if (0..=DAY_MS).contains(&(ev.timestamp_ms - ts)) {
                    out.push(make_finding("DET-014", DOM, AttackPathSeverity::Critical, &["T1098.001"], actor, &ev.target_resource, &ev.subscription_id, ts, Some(ev.timestamp_ms), false, "App ownership takeover chained to credential injection within 24h", "비승인 앱 소유자 추가 후 24시간 내 자격증명이 주입되었습니다.", vec![format!("cred={}", ev.event_type)]));
                }
            }
        }
    }
}

fn detect_det_015_permissive_fic(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "app_fic_added" {
            let subj = attr(&ev.attributes, "subject").to_ascii_lowercase();
            let weak = subj.contains(":pull_request") || subj.contains('*') || (!subj.contains(":ref:refs/heads/") && !subj.contains(":environment:"));
            if weak {
                out.push(make_finding("DET-015", DOM, AttackPathSeverity::Critical, &["T1098.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Overly permissive OIDC FIC subject allows forks or PRs", "브랜치·환경 고정이 누락되거나 PR을 허용하는 느슨한 OIDC FIC가 등록되었습니다.", vec![format!("subject={subj}")]));
            }
        }
    }
}

fn detect_det_016_system_mi_pivot(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut mutated: BTreeMap<String, i64> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "workload_code_updated" {
            mutated.insert(ev.target_resource.to_ascii_lowercase(), ev.timestamp_ms);
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "system_mi_api_call" && attr_bool(&ev.attributes, "first_seen_privileged_api") {
            let wl = attr(&ev.attributes, "workload_resource").to_ascii_lowercase();
            if let Some(&ts) = mutated.get(&wl) {
                if (0..=DAY_MS).contains(&(ev.timestamp_ms - ts)) {
                    out.push(make_finding("DET-016", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, ts, Some(ev.timestamp_ms), false, "Code mutation followed by novel privileged System-Assigned MI call", "워크로드 코드 변경 직후 System-Assigned MI의 미호출 고권한 API 호출이 발생했습니다.", vec![format!("workload={wl}")]));
                }
            }
        }
    }
}

fn detect_det_017_uami_temp_compute(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut attached: BTreeMap<String, (i64, String, String)> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "uami_attached_to_compute" && attr_bool(&ev.attributes, "high_priv_uami") {
            attached.insert(ev.target_resource.to_ascii_lowercase(), (ev.timestamp_ms, ev.actor.clone(), ev.subscription_id.clone()));
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "compute_deleted" {
            if let Some(&(ts, ref actor, ref sub)) = attached.get(&ev.target_resource.to_ascii_lowercase()) {
                if (0..=ONE_HOUR_MS).contains(&(ev.timestamp_ms - ts)) {
                    out.push(make_finding("DET-017", DOM, AttackPathSeverity::Critical, &["T1078.004"], actor, &ev.target_resource, sub, ts, Some(ev.timestamp_ms), false, "High-priv UAMI attached to temporary compute deleted within 1h", "고권한 UAMI가 1시간 내 삭제된 임시 컴퓨트에 단명 부착되어 IMDS 탈취가 의심됩니다.", vec![format!("lifetime_secs={}", (ev.timestamp_ms - ts) / 1_000)]));
                }
            }
        }
    }
}

fn detect_det_018_first_party_enum(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "first_party_delegated_enum" && attr_u64(&ev.attributes, "enumeration_requests").unwrap_or(0) >= 100 {
            out.push(make_finding("DET-018", DOM, AttackPathSeverity::High, &["T1087.004"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "First-party app executed excessive delegated enumeration", "1st-Party 앱 위임 스코프로 비정상 대량 디렉터리·ARM 열거가 탐지되었습니다.", vec![format!("count={}", attr(&ev.attributes, "enumeration_requests"))]));
        }
    }
}

fn detect_det_019_dormant_sp_revival(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "dormant_sp_resurrection"
            && attr_i64(&ev.attributes, "dormant_days").unwrap_or(0) >= 90
            && attr_bool(&ev.attributes, "arm_write_observed")
        {
            out.push(make_finding("DET-019", DOM, AttackPathSeverity::Critical, &["T1078.004"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "90-day dormant Service Principal revived with ARM writes", "90일 이상 휴면 Service Principal이 부활하여 다중 구독 ARM 쓰기를 수행했습니다.", vec![format!("dormant_days={}", attr(&ev.attributes, "dormant_days"))]));
        }
    }
}

fn detect_det_020_graph_self_escalation(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "graph_role_grant"
            && (attr(&ev.attributes, "granted_role").contains("RoleManagement.ReadWrite.Directory")
                || attr_bool(&ev.attributes, "self_or_peer_sp_escalation"))
        {
            out.push(make_finding("DET-020", DOM, AttackPathSeverity::Critical, &["T1098.003"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Two-step Graph API self privilege escalation by Service Principal", "Service Principal이 Graph API 2단계 연쇄로 최고 디렉터리 권한으로 스스로 권한을 높였습니다.", vec![format!("role={}", attr(&ev.attributes, "granted_role"))]));
        }
    }
}

fn detect_det_021_redirect_uri_hijack(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "app_redirect_uri_updated" && !attr_bool(&ev.attributes, "owned_domain") {
            let uri = attr(&ev.attributes, "added_redirect_uri");
            if !uri.is_empty() && fdai_contracts::loopback::loopback_url_host(uri) != Some("localhost") {
                out.push(make_finding("DET-021", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "External unowned Redirect URI added to App Registration", "앱 등록 Redirect URI에 비소유 외부 콜백 주소가 삽입되었습니다.", vec![format!("uri={uri}")]));
            }
        }
    }
}

fn detect_det_022_token_lifetime_extend(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "token_lifetime_policy_write" && attr_i64(&ev.attributes, "access_token_lifetime_secs").unwrap_or(0) > 3_600 {
            out.push(make_finding("DET-022", DOM, AttackPathSeverity::High, &["T1556"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "TokenLifetimePolicy extended access token TTL beyond 1h", "tokenLifetimePolicy가 기본 1시간을 초과하도록 연장 변조되었습니다.", vec![format!("ttl_secs={}", attr(&ev.attributes, "access_token_lifetime_secs"))]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use crate::subscription_security_shield::extended_threats::types::ExtendedRuntimeEvent;

    fn ev(t: &str, target: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs {
            attributes.insert((*k).to_string(), (*v).to_string());
        }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "sp-a".to_string(), target_resource: target.to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_b_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_b(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let b = ExtendedTelemetryBundle {
            now_ms: base + 10_000,
            runtime_events: vec![
                ev("app_x509_cert_added", "app-12", base, &[]),
                ev("app_x509_cert_removed", "app-12", base + 120_000, &[]),
                ev("app_audience_changed", "app-13", base, &[("new_sign_in_audience", "AzureADMultipleOrgs")]),
                ev("app_owner_added", "app-14", base, &[("approved_owner", "false")]),
                ev("app_secret_added", "app-14", base + 60_000, &[]),
                ev("app_fic_added", "app-15", base, &[("subject", "repo:org/r:pull_request")]),
                ev("workload_code_updated", "func-16", base, &[]),
                ev("system_mi_api_call", "kv-16", base + 60_000, &[("workload_resource", "func-16"), ("first_seen_privileged_api", "true")]),
                ev("uami_attached_to_compute", "vm-17", base, &[("high_priv_uami", "true")]),
                ev("compute_deleted", "vm-17", base + 300_000, &[]),
                ev("first_party_delegated_enum", "graph", base, &[("enumeration_requests", "250")]),
                ev("dormant_sp_resurrection", "sp-19", base, &[("dormant_days", "140"), ("arm_write_observed", "true")]),
                ev("graph_role_grant", "sp-20", base, &[("granted_role", "RoleManagement.ReadWrite.Directory")]),
                ev("app_redirect_uri_updated", "app-21", base, &[("owned_domain", "false"), ("added_redirect_uri", "https://attacker.invalid/cb")]),
                ev("token_lifetime_policy_write", "pol-22", base, &[("access_token_lifetime_secs", "86400")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_b(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 12..=22 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }

    #[test]
    fn redirect_uri_on_a_local_lookalike_host_is_reported() {
        let count = |uri: &str| {
            let b = ExtendedTelemetryBundle {
                runtime_events: vec![ev("app_redirect_uri_updated", "app-21", 1, &[("added_redirect_uri", uri)])],
                ..Default::default()
            };
            evaluate_domain_b(&b).iter().filter(|f| f.detector_id == "DET-021").count()
        };
        assert_eq!(count("http://localhost:8400/cb"), 0);
        assert_eq!(count("https://localhost/cb"), 0);
        assert_eq!(count("https://localhost.attacker.invalid/cb"), 1);
        assert_eq!(count("http://localhost:x@attacker.invalid/cb"), 1);
    }
}
