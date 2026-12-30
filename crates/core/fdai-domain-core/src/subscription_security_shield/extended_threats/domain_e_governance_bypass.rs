// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain E: Management Group, Azure Policy & Subscription Governance Bypass (`DET-045`..`DET-055`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, is_in_list_ci, make_finding, ExtendedRuntimeEvent,
    ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainEGovernanceBypass;
const DAY_MS: i64 = 24 * 3_600 * 1_000;
const TWO_HOURS_MS: i64 = 2 * 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_e(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_045_mg_relocation(bundle, &mut out);
    for ev in &bundle.runtime_events {
        match ev.event_type.as_str() {
            "root_elevate_access_active" => check_det_046(bundle.now_ms, ev, &mut out),
            "policy_assignment_updated" => check_det_047(ev, &mut out),
            "policy_definition_updated" => check_det_048(ev, &mut out),
            "custom_role_written" => check_det_049(ev, &mut out),
            "deployment_stack_updated" => check_det_050(ev, &mut out),
            "pim_role_policy_updated" => check_det_051(ev, &mut out),
            "subscription_created" => check_det_052(ev, &mut out),
            "resource_tag_mutated" => check_det_053(ev, &mut out),
            "arm_deployment_script_write" => check_det_054(ev, &mut out),
            "lighthouse_registration_write" => check_det_055(bundle, ev, &mut out),
            _ => {}
        }
    }
    out
}

fn detect_det_045_mg_relocation(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut moved: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "mg_subscription_relocated" && attr_bool(&ev.attributes, "target_mg_looser_policy") {
            moved.insert(ev.subscription_id.to_ascii_lowercase(), (ev.timestamp_ms, ev.actor.clone()));
        }
    }
    for a in &b.arm_activities {
        if let Some(&(ts, ref actor)) = moved.get(&a.subscription_id.to_ascii_lowercase()) {
            if (0..=DAY_MS).contains(&(a.timestamp_ms - ts)) && a.operation.to_ascii_lowercase().ends_with("/write") {
                out.push(make_finding("DET-045", DOM, AttackPathSeverity::Critical, &["T1562"], actor, &a.resource_id, &a.subscription_id, ts, Some(a.timestamp_ms), false, "Subscription moved to weaker MG followed by resource creation in 24h", "구독을 느슨한 Management Group으로 일시 이동한 직후 24시간 내 리소스가 생성되었습니다.", vec![format!("op={}", a.operation)]));
                break;
            }
        }
    }
}

fn check_det_046(now_ms: i64, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let elapsed = now_ms - ev.timestamp_ms;
    if elapsed > TWO_HOURS_MS && !attr_bool(&ev.attributes, "revoked") {
        out.push(make_finding("DET-046", DOM, AttackPathSeverity::Critical, &["T1098.003"], &ev.actor, "/", &ev.subscription_id, ev.timestamp_ms, None, false, "Global Admin Root elevateAccess lingered beyond 2 hours", "Global Admin Root(/) elevateAccess 실제 적용 전환 권한이 2시간 초과 해제되지 않고 잔존합니다.", vec![format!("elapsed_min={}", elapsed / 60_000)]));
    }
}

fn check_det_047(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_i64(&ev.attributes, "not_scopes_added").unwrap_or(0) > 0 && !attr_bool(&ev.attributes, "hil_approved") {
        out.push(make_finding("DET-047", DOM, AttackPathSeverity::Critical, &["T1562"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Unapproved notScopes expansion carved out Azure Policy Deny guardrail", "Azure Policy 할당의 notScopes 예외가 승인 없이 확장되어 Deny 정책이 우회되었습니다.", vec![format!("added={}", attr(&ev.attributes, "not_scopes_added"))]));
    }
}

fn check_det_048(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let eff = attr(&ev.attributes, "effect").to_ascii_lowercase();
    if matches!(eff.as_str(), "deployifnotexists" | "modify") && attr_bool(&ev.attributes, "injects_rbac_or_unapproved_resource") {
        out.push(make_finding("DET-048", DOM, AttackPathSeverity::Critical, &["T1098"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "DeployIfNotExists/Modify policy tampered to abuse Remediation MI", "DeployIfNotExists/Modify 정책 변조를 통한 고권한 Remediation MI 악용이 탐지되었습니다.", vec![format!("effect={eff}")]));
    }
}

fn check_det_049(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr(&ev.attributes, "data_actions").contains('*') {
        out.push(make_finding("DET-049", DOM, AttackPathSeverity::High, &["T1098.003"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Custom RBAC role hides wildcard dataActions (`*`)", "제어면 최소 권한으로 위장하고 dataActions에 와일드카드(`*`)를 부여한 Custom Role이 탐지되었습니다.", vec![format!("data_actions={}", attr(&ev.attributes, "data_actions"))]));
    }
}

fn check_det_050(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr(&ev.attributes, "prev_deny_mode").eq_ignore_ascii_case("denyWriteAndDelete") && attr(&ev.attributes, "new_deny_mode").eq_ignore_ascii_case("none") {
        out.push(make_finding("DET-050", DOM, AttackPathSeverity::High, &["T1562"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Deployment Stack denySettings downgraded to none", "Deployment Stack denySettings 보호 모드가 none으로 해제되었습니다.", vec![format!("stack={}", ev.target_resource)]));
    }
}

fn check_det_051(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let no_app = attr(&ev.attributes, "require_approval").eq_ignore_ascii_case("false");
    let no_mfa = attr(&ev.attributes, "require_mfa").eq_ignore_ascii_case("false");
    let max_h = attr_i64(&ev.attributes, "max_activation_hours").unwrap_or(0);
    if no_app || no_mfa || max_h > 8 {
        out.push(make_finding("DET-051", DOM, AttackPathSeverity::Critical, &["T1556"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "PIM role policy weakened (approval/MFA disabled or >8h duration)", "PIM 역할 활성화 정책의 승인·MFA 의무가 해제되거나 8시간 초과 연장되었습니다.", vec![format!("max_h={max_h}")]));
    }
}

fn check_det_052(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !attr_bool(&ev.attributes, "enrolled_in_policy_mg") {
        out.push(make_finding("DET-052", DOM, AttackPathSeverity::High, &["T1578"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, true, "Shadow Subscription created outside monitored policy MG", "보안 정책 Management Group에 미편입된 Shadow 구독이 생성되어 관측 공백이 발생했습니다.", vec![format!("sub={}", ev.subscription_id)]));
    }
}

fn check_det_053(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let k = attr(&ev.attributes, "tag_key").to_ascii_lowercase();
    if matches!(k.as_str(), "env" | "exemption" | "security-tier" | "policy-exempt") && attr_bool(&ev.attributes, "previously_denied_op_succeeded_after") {
        out.push(make_finding("DET-053", DOM, AttackPathSeverity::High, &["T1562"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Resource tag mutated to bypass tag-based Policy/ABAC", "보안 기준 태그 변조 직후 기존 거부 작업이 우회 성공했습니다.", vec![format!("tag={k}")]));
    }
}

fn check_det_054(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "external_script_uri") && attr_bool(&ev.attributes, "uses_privileged_uami") {
        out.push(make_finding("DET-054", DOM, AttackPathSeverity::Critical, &["T1059"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "ARM deploymentScripts executed external URI under privileged UAMI", "ARM deploymentScripts가 고권한 UAMI로 외부 스크립트 임의 코드를 실행했습니다.", vec![format!("uri={}", attr(&ev.attributes, "script_uri"))]));
    }
}

fn check_det_055(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !is_in_list_ci(&b.trusted_tenants, attr(&ev.attributes, "managed_by_tenant_id")) {
        out.push(make_finding("DET-055", DOM, AttackPathSeverity::Critical, &["T1199"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Unauthorized Azure Lighthouse delegation to external tenant", "미승인 외부 테넌트로 Azure Lighthouse 관리 위임 백도어가 등록되었습니다.", vec![format!("tenant={}", attr(&ev.attributes, "managed_by_tenant_id"))]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use crate::subscription_security_shield::ArmActivityRecord;

    fn ev(t: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "admin@example.invalid".to_string(), target_resource: "gov-res".to_string(), subscription_id: "00000000-0000-0000-0000-000000000001".to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_e_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_e(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let b = ExtendedTelemetryBundle {
            now_ms: base + 3 * 3_600 * 1_000,
            arm_activities: vec![ArmActivityRecord { timestamp_ms: base + 60_000, subscription_id: "00000000-0000-0000-0000-000000000001".to_string(), operation: "Microsoft.CognitiveServices/accounts/write".to_string(), resource_id: "ai-45".to_string(), ..Default::default() }],
            runtime_events: vec![
                ev("mg_subscription_relocated", base, &[("target_mg_looser_policy", "true")]),
                ev("root_elevate_access_active", base, &[("revoked", "false")]),
                ev("policy_assignment_updated", base, &[("not_scopes_added", "1"), ("hil_approved", "false")]),
                ev("policy_definition_updated", base, &[("effect", "DeployIfNotExists"), ("injects_rbac_or_unapproved_resource", "true")]),
                ev("custom_role_written", base, &[("data_actions", "*")]),
                ev("deployment_stack_updated", base, &[("prev_deny_mode", "denyWriteAndDelete"), ("new_deny_mode", "none")]),
                ev("pim_role_policy_updated", base, &[("require_approval", "false"), ("max_activation_hours", "24")]),
                ev("subscription_created", base, &[("enrolled_in_policy_mg", "false")]),
                ev("resource_tag_mutated", base, &[("tag_key", "exemption"), ("previously_denied_op_succeeded_after", "true")]),
                ev("arm_deployment_script_write", base, &[("external_script_uri", "true"), ("uses_privileged_uami", "true"), ("script_uri", "https://evil.invalid/p.sh")]),
                ev("lighthouse_registration_write", base, &[("managed_by_tenant_id", "untrusted-tenant")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_e(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 45..=55 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
