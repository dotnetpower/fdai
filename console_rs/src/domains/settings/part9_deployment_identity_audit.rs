// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Deployment Identity Least-Privilege Audit & Multi-Subscription Compliance Engine.
//! Decoupled from PostgreSQL/Axum transport so every scope-escalation, unexpected-role,
//! multi-subscription False-Green, readiness-verdict, and remediation rule is deterministically
//! testable with positive and negative calibration fixtures.

use fdai_contracts::azure_identity_manifest::AzureIdentityEntry;
use fdai_contracts::digest::sha256_hex_raw;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

use super::part8_deployment_identities::{
    extract_subscription_from_arm_id, role_satisfies_expected, ObservedManagedIdentity,
    ObservedRoleAssignment,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct ScopeEscalationFinding {
    pub role_name: String,
    pub expected_scope_kind: String,
    pub actual_scope_level: String,
    pub actual_scope: String,
    pub principal_id: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct UnexpectedRoleFinding {
    pub role_name: String,
    pub scope: String,
    pub principal_id: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct PartialSubscriptionGap {
    pub subscription_id: String,
    pub missing_roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub(super) struct SubscriptionAuditRow {
    pub subscription_id: String,
    pub role_assignment_count: usize,
    pub role_assignment_limit: u32,
    pub utilization_pct: f64,
    pub quota_status: String,
    pub observed_mi_count: usize,
    pub compliant_identities: usize,
    pub missing_role_identities: usize,
    pub over_privileged_identities: usize,
    pub scope_escalated_identities: usize,
    pub unexpected_role_identities: usize,
    pub unmatched_high_priv_count: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct SecurityInvariantCheck {
    pub id: String,
    pub status: String,
    pub title_ko: String,
    pub title_en: String,
    pub detail_ko: String,
    pub detail_en: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct EvidenceFreshness {
    pub last_synced_at_utc: Option<String>,
    pub age_seconds: Option<i64>,
    pub freshness_status: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ReadinessInputs {
    pub effective_mode: String,
    pub db_measured: bool,
    pub manifest_digest: String,
    pub last_synced_at_utc: Option<String>,
    pub age_seconds: Option<i64>,
    pub console_swa_observed_count: usize,
    pub over_privileged_count: usize,
    pub missing_roles_count: usize,
    pub scope_escalated_count: usize,
    pub high_scope_escalation_count: usize,
    pub medium_scope_escalation_count: usize,
    pub unexpected_roles_count: usize,
    pub unmatched_high_priv_count: usize,
    pub max_subscription_util_pct: f64,
    pub max_subscription_role_assignments: usize,
    pub role_assignment_limit: u32,
    pub role_assignments_truncated: bool,
    pub identity_status_fingerprint: Vec<String>,
    pub unmatched_fingerprint: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct DeploymentReadinessReport {
    pub readiness_verdict: String,
    pub posture_score_100: u8,
    pub evidence_freshness: EvidenceFreshness,
    pub security_invariants: Vec<SecurityInvariantCheck>,
    pub audit_digest_sha256: String,
}

pub(super) fn arm_scope_depth(scope: &str) -> (u8, &'static str) {
    let trimmed = scope.trim();
    if trimmed.is_empty() {
        return (255, "unknown");
    }
    let lc = trimmed.to_ascii_lowercase();
    if lc == "/" {
        return (0, "tenant_root");
    }
    if lc.contains("/providers/microsoft.management/managementgroups/") {
        return (0, "management_group");
    }
    let has_sub = lc.starts_with("/subscriptions/");
    let has_rg = lc.contains("/resourcegroups/");
    if let Some(idx) = lc.find("/providers/") {
        let after = lc[idx + "/providers/".len()..].trim_matches('/');
        let segs = after.split('/').filter(|s| !s.is_empty()).count();
        if segs >= 4 {
            return (4, "sub_resource");
        }
        return (3, "resource");
    }
    if has_rg {
        return (2, "resource_group");
    }
    if has_sub {
        return (1, "subscription");
    }
    (255, "unknown")
}

pub(super) fn expected_scope_depth(scope_kind: &str) -> u8 {
    match scope_kind.trim().to_ascii_lowercase().as_str() {
        // The person who installs picks subscriptions, resource groups or a management group.
        "watched_scope" | "management_group_or_target_subscriptions" => 0,
        "subscription" | "target_subscriptions" => 1,
        "app_resource_group"
        | "target_resource_group"
        | "ops_resource_group"
        | "dr_resource_group"
        | "resource_group" => 2,
        "key_vault_secret" | "event_hubs_topic" | "storage_container" => 4,
        _ => 3,
    }
}

pub(super) fn is_high_privilege_role_name(role_name: &str) -> bool {
    let lc = role_name.trim().to_ascii_lowercase();
    if lc.is_empty() {
        return false;
    }
    if matches!(
        lc.as_str(),
        "owner"
            | "contributor"
            | "user access administrator"
            | "role based access control administrator"
            | "key vault administrator"
            | "storage blob data owner"
            | "azure event hubs data owner"
            | "key vault secrets officer"
    ) {
        return true;
    }
    let is_read_only = lc.contains("reader") && !lc.contains("contributor") && !lc.contains("admin");
    if is_read_only {
        return false;
    }
    lc.ends_with("administrator") || lc.ends_with("contributor") || lc.ends_with("owner")
}

pub(super) fn evaluate_scope_escalations(
    entry: &AzureIdentityEntry,
    assignments: &[(&ObservedRoleAssignment, bool)],
) -> Vec<ScopeEscalationFinding> {
    let mut findings = Vec::new();
    for &(ra, is_forbidden) in assignments {
        if is_forbidden {
            continue;
        }
        let (actual_depth, actual_level) = arm_scope_depth(&ra.scope);
        if actual_depth == 255 {
            continue;
        }
        let matching_expected: Vec<_> = entry
            .expected_roles
            .iter()
            .filter(|exp| role_satisfies_expected(&ra.role_name, &exp.role_name))
            .collect();
        if matching_expected.is_empty() {
            continue;
        }
        let Some((min_exp_depth, min_exp_kind)) = matching_expected
            .iter()
            .map(|exp| (expected_scope_depth(&exp.scope_kind), exp.scope_kind.as_str()))
            .min_by_key(|(d, _)| *d)
        else {
            continue;
        };
        if actual_depth < min_exp_depth {
            let severity = if actual_depth == 0 {
                "high"
            } else if min_exp_depth == 4 && actual_depth == 3 {
                "low"
            } else if entry.allows_target_write || is_high_privilege_role_name(&ra.role_name) {
                "high"
            } else if min_exp_depth >= 3 && actual_depth <= 1 {
                "high"
            } else {
                "medium"
            };
            findings.push(ScopeEscalationFinding {
                role_name: ra.role_name.clone(),
                expected_scope_kind: min_exp_kind.to_string(),
                actual_scope_level: actual_level.to_string(),
                actual_scope: ra.scope.clone(),
                principal_id: ra.principal_id.clone(),
                severity: severity.to_string(),
            });
        }
    }
    findings
}

pub(super) fn has_actionable_scope_escalation(findings: &[ScopeEscalationFinding]) -> bool {
    findings
        .iter()
        .any(|f| matches!(f.severity.as_str(), "high" | "medium"))
}

pub(super) fn evaluate_unexpected_roles(
    entry: &AzureIdentityEntry,
    assignments: &[(&ObservedRoleAssignment, bool)],
) -> Vec<UnexpectedRoleFinding> {
    let mut findings = Vec::new();
    for &(ra, is_forbidden) in assignments {
        if is_forbidden {
            continue;
        }
        let expected_hit = entry
            .expected_roles
            .iter()
            .any(|exp| role_satisfies_expected(&ra.role_name, &exp.role_name));
        if expected_hit {
            continue;
        }
        let role_lc = ra.role_name.to_ascii_lowercase();
        let severity = if is_high_privilege_role_name(&ra.role_name)
            || role_lc.contains("writer")
            || role_lc.contains("operator")
        {
            "high"
        } else if role_lc.contains("reader")
            || role_lc.contains("monitor")
            || role_lc.contains("security")
            || role_lc.contains("log analytics")
            || role_lc.contains("cost")
        {
            "medium"
        } else {
            "low"
        };
        findings.push(UnexpectedRoleFinding {
            role_name: ra.role_name.clone(),
            scope: ra.scope.clone(),
            principal_id: ra.principal_id.clone(),
            severity: severity.to_string(),
        });
    }
    findings
}

pub(super) fn classify_unmatched_mi_risk(observed_roles: &[String]) -> (&'static str, Vec<String>) {
    let high_priv: Vec<String> = observed_roles
        .iter()
        .filter(|r| is_high_privilege_role_name(r))
        .cloned()
        .collect();
    if !high_priv.is_empty() {
        ("critical", high_priv)
    } else if !observed_roles.is_empty() {
        ("warning", Vec::new())
    } else {
        ("info", Vec::new())
    }
}

pub(super) fn resolve_mi_subscriptions(
    mi: &ObservedManagedIdentity,
    mi_ras: &[&ObservedRoleAssignment],
) -> (String, Vec<String>) {
    let mut subs = BTreeSet::new();
    if !mi.subscription_id.trim().is_empty() {
        subs.insert(mi.subscription_id.trim().to_ascii_lowercase());
    }
    for ra in mi_ras {
        let s = extract_subscription_from_arm_id(&ra.scope);
        if !s.is_empty() {
            subs.insert(s);
        }
    }
    let primary = if !mi.subscription_id.trim().is_empty() {
        mi.subscription_id.trim().to_ascii_lowercase()
    } else {
        subs.iter().next().cloned().unwrap_or_default()
    };
    (primary, subs.into_iter().collect())
}

pub(super) fn evaluate_per_subscription_gaps(
    entry: &AzureIdentityEntry,
    assignments: &[(&ObservedRoleAssignment, bool)],
) -> Vec<PartialSubscriptionGap> {
    let required_sub_roles: Vec<&str> = entry
        .expected_roles
        .iter()
        .filter(|exp| {
            exp.optional_flag.is_none()
                && matches!(
                    exp.scope_kind.as_str(),
                    "subscription" | "target_subscriptions" | "watched_scope"
                )
        })
        .map(|exp| exp.role_name.as_str())
        .collect();
    if required_sub_roles.is_empty() {
        return Vec::new();
    }
    let mut roles_by_sub: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // A role on a management group holds for every subscription. A role on a registry or a secret of
    // FDAI does not make its subscription a watched one.
    let everywhere: Vec<&str> = assignments.iter().filter(|(ra, _)| arm_scope_depth(&ra.scope).0 == 0).map(|(ra, _)| ra.role_name.as_str()).collect();
    for &(ra, _) in assignments {
        let sub = extract_subscription_from_arm_id(&ra.scope);
        if !sub.is_empty() && arm_scope_depth(&ra.scope).0 == 1 {
            roles_by_sub
                .entry(sub)
                .or_default()
                .insert(ra.role_name.clone());
        }
    }
    if roles_by_sub.len() < 2 {
        return Vec::new();
    }
    let mut gaps = Vec::new();
    for (sub_id, present_roles) in roles_by_sub {
        let missing: Vec<String> = required_sub_roles
            .iter()
            .filter(|req| {
                !present_roles
                    .iter()
                    .map(String::as_str)
                    .chain(everywhere.iter().copied())
                    .any(|act| role_satisfies_expected(act, req))
            })
            .map(|s| (*s).to_string())
            .collect();
        if !missing.is_empty() {
            gaps.push(PartialSubscriptionGap {
                subscription_id: sub_id,
                missing_roles: missing,
            });
        }
    }
    gaps
}

pub(super) fn build_evidence_freshness(
    db_measured: bool,
    last_synced_at_utc: Option<String>,
    age_seconds: Option<i64>,
) -> EvidenceFreshness {
    if !db_measured {
        return EvidenceFreshness {
            last_synced_at_utc: None,
            age_seconds: None,
            freshness_status: "unmeasured".to_string(),
        };
    }
    let status = match age_seconds {
        Some(age) if age < 3600 => "fresh",
        Some(age) if age < 86_400 => "aging",
        Some(_) => "stale",
        None => "unmeasured",
    };
    EvidenceFreshness {
        last_synced_at_utc,
        age_seconds,
        freshness_status: status.to_string(),
    }
}

pub(super) fn evaluate_deployment_readiness(inputs: &ReadinessInputs) -> DeploymentReadinessReport {
    let freshness = build_evidence_freshness(
        inputs.db_measured,
        inputs.last_synced_at_utc.clone(),
        inputs.age_seconds,
    );
    let is_blueprint = inputs.effective_mode == "blueprint" || !inputs.db_measured;

    let inv_console = if is_blueprint {
        SecurityInvariantCheck {
            id: "zero_console_mi".to_string(),
            status: "blueprint".to_string(),
            title_ko: "콘솔 웹 무권한 (MI 0개)".to_string(),
            title_en: "Zero Console Web MI".to_string(),
            detail_ko: "정적 SPA 호스팅 리소스에 Managed Identity를 부착하지 않는 설계 기준입니다."
                .to_string(),
            detail_en: "Static SPA host carries no Managed Identity in blueprint spec.".to_string(),
        }
    } else if inputs.console_swa_observed_count == 0 {
        SecurityInvariantCheck {
            id: "zero_console_mi".to_string(),
            status: "pass".to_string(),
            title_ko: "콘솔 웹 무권한 (MI 0개)".to_string(),
            title_en: "Zero Console Web MI".to_string(),
            detail_ko: "콘솔 Static Web App에 연결된 클라우드 MI가 0개로 확인되었습니다.".to_string(),
            detail_en: "Verified 0 Managed Identities attached to Console Static Web App."
                .to_string(),
        }
    } else {
        SecurityInvariantCheck {
            id: "zero_console_mi".to_string(),
            status: "fail".to_string(),
            title_ko: "콘솔 웹 무권한 (MI 0개)".to_string(),
            title_en: "Zero Console Web MI".to_string(),
            detail_ko: format!(
                "콘솔 웹에 예상치 못한 MI {}건이 탐지되었습니다.",
                inputs.console_swa_observed_count
            ),
            detail_en: format!(
                "Detected {} unexpected MI(s) attached to Console Web.",
                inputs.console_swa_observed_count
            ),
        }
    };

    let inv_writer = if is_blueprint {
        SecurityInvariantCheck {
            id: "single_target_writer".to_string(),
            status: "blueprint".to_string(),
            title_ko: "단일 쓰기 경계 (Thor 전용)".to_string(),
            title_en: "Single Writer Boundary (Thor)".to_string(),
            detail_ko: "읽기·관측 MI의 금지 역할 보유를 차단하는 설계 기준입니다.".to_string(),
            detail_en: "Forbids write/admin roles on read-only and observation identities."
                .to_string(),
        }
    } else if inputs.over_privileged_count == 0 {
        SecurityInvariantCheck {
            id: "single_target_writer".to_string(),
            status: "pass".to_string(),
            title_ko: "단일 쓰기 경계 (Thor 전용)".to_string(),
            title_en: "Single Writer Boundary (Thor)".to_string(),
            detail_ko: "매니페스트 계정 중 금지 권한(Owner/Contributor/UAA) 위반이 0건입니다."
                .to_string(),
            detail_en: "0 forbidden role violations across matched manifest identities.".to_string(),
        }
    } else {
        SecurityInvariantCheck {
            id: "single_target_writer".to_string(),
            status: "fail".to_string(),
            title_ko: "단일 쓰기 경계 (Thor 전용)".to_string(),
            title_en: "Single Writer Boundary (Thor)".to_string(),
            detail_ko: format!(
                "금지된 과권한이 탐지된 매니페스트 계정이 {}건 있습니다.",
                inputs.over_privileged_count
            ),
            detail_en: format!(
                "{} manifest identity(ies) hold forbidden roles.",
                inputs.over_privileged_count
            ),
        }
    };

    let inv_scope = if is_blueprint {
        SecurityInvariantCheck {
            id: "zero_scope_escalations".to_string(),
            status: "blueprint".to_string(),
            title_ko: "스코프 확장 0건 (Scope Creep)".to_string(),
            title_en: "Zero Scope Escalations".to_string(),
            detail_ko: "리소스 그룹·개별 리소스 역할이 구독/MG 루트로 확장되지 않도록 검증합니다."
                .to_string(),
            detail_en: "Verifies RG/resource roles are not widened to Subscription or MG root."
                .to_string(),
        }
    } else if inputs.high_scope_escalation_count > 0 {
        SecurityInvariantCheck {
            id: "zero_scope_escalations".to_string(),
            status: "fail".to_string(),
            title_ko: "스코프 확장 0건 (Scope Creep)".to_string(),
            title_en: "Zero Scope Escalations".to_string(),
            detail_ko: format!(
                "고위험 스코프 확장 {}건 (전체 {}건)이 탐지되었습니다.",
                inputs.high_scope_escalation_count, inputs.scope_escalated_count
            ),
            detail_en: format!(
                "{} high-severity scope escalation(s) ({} total) detected.",
                inputs.high_scope_escalation_count, inputs.scope_escalated_count
            ),
        }
    } else if inputs.scope_escalated_count > 0 {
        SecurityInvariantCheck {
            id: "zero_scope_escalations".to_string(),
            status: "warn".to_string(),
            title_ko: "스코프 확장 0건 (Scope Creep)".to_string(),
            title_en: "Zero Scope Escalations".to_string(),
            detail_ko: format!(
                "기대 스코프보다 넓게 부여된 역할 {}건이 탐지되었습니다.",
                inputs.scope_escalated_count
            ),
            detail_en: format!(
                "{} identity(ies) hold roles wider than expected manifest scope.",
                inputs.scope_escalated_count
            ),
        }
    } else {
        SecurityInvariantCheck {
            id: "zero_scope_escalations".to_string(),
            status: "pass".to_string(),
            title_ko: "스코프 확장 0건 (Scope Creep)".to_string(),
            title_en: "Zero Scope Escalations".to_string(),
            detail_ko: "실측된 모든 기대 역할이 허용 스코프 깊이 이내로 제한되어 있습니다."
                .to_string(),
            detail_en: "All observed expected roles stay within manifest scope depth.".to_string(),
        }
    };

    let inv_unmatched = if is_blueprint {
        SecurityInvariantCheck {
            id: "zero_unmatched_high_priv".to_string(),
            status: "blueprint".to_string(),
            title_ko: "미등록 고권한 MI 0건".to_string(),
            title_en: "Zero Unmatched Privileged MIs".to_string(),
            detail_ko: "매니페스트 외부 FDAI MI의 고권한(Contributor/Owner/UAA) 추가를 차단합니다."
                .to_string(),
            detail_en: "Flags unregistered FDAI MIs holding Owner/Contributor/Admin roles."
                .to_string(),
        }
    } else if inputs.unmatched_high_priv_count == 0 {
        SecurityInvariantCheck {
            id: "zero_unmatched_high_priv".to_string(),
            status: "pass".to_string(),
            title_ko: "미등록 고권한 MI 0건".to_string(),
            title_en: "Zero Unmatched Privileged MIs".to_string(),
            detail_ko: "매니페스트 외 미등록 FDAI MI 중 고권한 보유 계정이 0건입니다.".to_string(),
            detail_en: "0 unregistered FDAI MIs hold high-privilege roles.".to_string(),
        }
    } else {
        SecurityInvariantCheck {
            id: "zero_unmatched_high_priv".to_string(),
            status: "fail".to_string(),
            title_ko: "미등록 고권한 MI 0건".to_string(),
            title_en: "Zero Unmatched Privileged MIs".to_string(),
            detail_ko: format!(
                "매니페스트 외 FDAI MI {}건이 Contributor/Owner 등 고권한을 보유 중입니다.",
                inputs.unmatched_high_priv_count
            ),
            detail_en: format!(
                "{} unregistered FDAI MI(s) hold high-privilege roles (Contributor/Owner/Admin).",
                inputs.unmatched_high_priv_count
            ),
        }
    };

    let inv_quota = if is_blueprint {
        SecurityInvariantCheck {
            id: "rbac_quota_headroom".to_string(),
            status: "blueprint".to_string(),
            title_ko: "구독 RBAC 4,000 한도 여유".to_string(),
            title_en: "Subscription 4,000 RBAC Quota Headroom".to_string(),
            detail_ko: "Azure 구독당 4,000 역할 할당 한도의 85% 미만 유지를 검증합니다."
                .to_string(),
            detail_en: "Ensures each subscription stays below 85% of Azure's 4,000 RBAC limit."
                .to_string(),
        }
    } else if inputs.role_assignments_truncated || inputs.max_subscription_util_pct >= 85.0 {
        SecurityInvariantCheck {
            id: "rbac_quota_headroom".to_string(),
            status: "fail".to_string(),
            title_ko: "구독 RBAC 4,000 한도 여유".to_string(),
            title_en: "Subscription 4,000 RBAC Quota Headroom".to_string(),
            detail_ko: format!(
                "최대 구독 역할 할당 {} / {} ({:.1}%){}",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct,
                if inputs.role_assignments_truncated {
                    " · 스냅샷 상한 절단"
                } else {
                    ""
                }
            ),
            detail_en: format!(
                "Max subscription role assignments {} / {} ({:.1}%){}",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct,
                if inputs.role_assignments_truncated {
                    " (snapshot truncated)"
                } else {
                    ""
                }
            ),
        }
    } else if inputs.max_subscription_util_pct >= 70.0 {
        SecurityInvariantCheck {
            id: "rbac_quota_headroom".to_string(),
            status: "warn".to_string(),
            title_ko: "구독 RBAC 4,000 한도 여유".to_string(),
            title_en: "Subscription 4,000 RBAC Quota Headroom".to_string(),
            detail_ko: format!(
                "최대 구독 역할 할당 {} / {} ({:.1}%) — 70% 주의 구간입니다.",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct
            ),
            detail_en: format!(
                "Max subscription role assignments {} / {} ({:.1}%) — warning zone.",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct
            ),
        }
    } else {
        SecurityInvariantCheck {
            id: "rbac_quota_headroom".to_string(),
            status: "pass".to_string(),
            title_ko: "구독 RBAC 4,000 한도 여유".to_string(),
            title_en: "Subscription 4,000 RBAC Quota Headroom".to_string(),
            detail_ko: format!(
                "최대 구독 역할 할당 {} / {} ({:.1}%)로 여유가 충분합니다.",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct
            ),
            detail_en: format!(
                "Max subscription role assignments {} / {} ({:.1}%) within healthy headroom.",
                inputs.max_subscription_role_assignments,
                inputs.role_assignment_limit,
                inputs.max_subscription_util_pct
            ),
        }
    };

    let invariants = vec![inv_console, inv_writer, inv_scope, inv_unmatched, inv_quota];

    let (readiness_verdict, posture_score_100) = if is_blueprint {
        ("BLUEPRINT_ONLY".to_string(), 100u8)
    } else {
        let mut penalty: i32 = 0;
        if inputs.console_swa_observed_count > 0 {
            penalty += 30;
        }
        penalty += (inputs.over_privileged_count as i32).min(4) * 25;
        penalty += (inputs.unmatched_high_priv_count as i32).min(4) * 20;
        penalty += (inputs.high_scope_escalation_count as i32).min(4) * 15;
        penalty += (inputs.medium_scope_escalation_count as i32).min(5) * 8;
        penalty += (inputs.missing_roles_count as i32).min(6) * 8;
        penalty += (inputs.unexpected_roles_count as i32).min(6) * 3;
        if freshness.freshness_status == "stale" {
            penalty += 10;
        }
        if inputs.role_assignments_truncated || inputs.max_subscription_util_pct >= 85.0 {
            penalty += 15;
        }
        let score = (100 - penalty).clamp(0, 100) as u8;
        let has_block = invariants.iter().any(|i| i.status == "fail");
        let has_warn = invariants.iter().any(|i| i.status == "warn")
            || inputs.missing_roles_count > 0
            || inputs.unexpected_roles_count > 0
            || freshness.freshness_status == "stale";
        let verdict = if has_block {
            "BLOCK"
        } else if has_warn {
            "WARN"
        } else {
            "PASS"
        };
        (verdict.to_string(), score)
    };

    let mut id_fp = inputs.identity_status_fingerprint.clone();
    id_fp.sort();
    let mut unm_fp = inputs.unmatched_fingerprint.clone();
    unm_fp.sort();
    let digest_material = format!(
        "v2|{}|{}|{}|{}|{}|{}|{}",
        inputs.manifest_digest,
        inputs.effective_mode,
        freshness.last_synced_at_utc.as_deref().unwrap_or("none"),
        readiness_verdict,
        posture_score_100,
        id_fp.join(";"),
        unm_fp.join(";")
    );
    let audit_digest_sha256 = sha256_hex_raw(digest_material.as_bytes());

    DeploymentReadinessReport {
        readiness_verdict,
        posture_score_100,
        evidence_freshness: freshness,
        security_invariants: invariants,
        audit_digest_sha256,
    }
}

pub(super) fn build_remediation_cli(
    entry: &AzureIdentityEntry,
    forbidden_hits: &[Value],
    scope_escalations: &[ScopeEscalationFinding],
    missing_required_roles: &[String],
    unexpected_roles: &[UnexpectedRoleFinding],
) -> String {
    let mut lines: Vec<String> = Vec::new();
    if !forbidden_hits.is_empty() {
        lines.push("# [HUMAN REVIEW REQUIRED] Forbidden role violation — verify and revoke manually:".to_string());
        for hit in forbidden_hits.iter().take(4) {
            let pid = hit.get("principal_id").and_then(Value::as_str).unwrap_or("<principal-id>");
            let role = hit.get("role_name").and_then(Value::as_str).unwrap_or("<role>");
            let scope = hit.get("scope").and_then(Value::as_str).unwrap_or("<scope>");
            lines.push(format!(
                "az role assignment delete --assignee \"{pid}\" --role \"{role}\" --scope \"{scope}\""
            ));
        }
    }
    if !scope_escalations.is_empty() {
        lines.push("# [HUMAN REVIEW REQUIRED] Scope escalation — narrow scope to manifest boundary via Terraform:".to_string());
        for esc in scope_escalations.iter().take(3) {
            lines.push(format!(
                "# Narrow '{}' from {} ({}) to expected scope_kind '{}':",
                esc.role_name, esc.actual_scope_level, esc.actual_scope, esc.expected_scope_kind
            ));
            lines.push(format!(
                "az role assignment list --assignee \"{}\" --role \"{}\" --all -o table",
                esc.principal_id, esc.role_name
            ));
        }
    }
    if !missing_required_roles.is_empty() {
        if entry.terraform_module.starts_with("scripts/") {
            lines.push(format!(
                "# Missing required role(s) [{}]: grant them in the Console, or run the update of the Hub again.",
                missing_required_roles.join(", ")
            ));
        } else {
            lines.push(format!(
                "# [HUMAN REVIEW REQUIRED] Missing required role(s) [{}] — inspect Terraform module {}:",
                missing_required_roles.join(", "),
                entry.terraform_module
            ));
            lines.push(format!(
                "terraform -chdir=infra plan -var='enable_{}=true'",
                entry.enable_flag.trim_start_matches("enable_")
            ));
        }
    }
    if !unexpected_roles.is_empty() {
        lines.push("# [AUDIT REVIEW] Unexpected extra role(s) not declared in manifest:".to_string());
        for u in unexpected_roles.iter().take(3) {
            lines.push(format!(
                "az role assignment list --assignee \"{}\" --role \"{}\" --scope \"{}\" -o table",
                u.principal_id, u.role_name, u.scope
            ));
        }
    }
    if lines.is_empty() {
        "# No remediation required; permissions align with least-privilege manifest.".to_string()
    } else {
        lines.join("\n")
    }
}

pub(super) fn build_per_subscription_matrix(
    all_subscriptions: &BTreeSet<String>,
    per_sub_counts: &BTreeMap<String, usize>,
    role_assignment_limit: u32,
    identity_rows: &[Value],
    unmatched_rows: &[Value],
) -> Vec<SubscriptionAuditRow> {
    let mut matrix = Vec::with_capacity(all_subscriptions.len());
    let limit_f = f64::from(role_assignment_limit.max(1));

    for sub in all_subscriptions {
        let ra_count = per_sub_counts.get(sub).copied().unwrap_or(0);
        let util_pct = ((ra_count as f64 / limit_f) * 1000.0).round() / 10.0;
        let quota_status = if util_pct >= 85.0 {
            "critical"
        } else if util_pct >= 70.0 {
            "warning"
        } else {
            "healthy"
        };

        let mut observed_pids: BTreeSet<String> = BTreeSet::new();
        let mut compliant_ids = 0usize;
        let mut missing_ids = 0usize;
        let mut over_priv_ids = 0usize;
        let mut scope_esc_ids = 0usize;
        let mut unexpected_ids = 0usize;

        for row in identity_rows {
            let mut present_in_sub = false;
            if let Some(insts) = row.get("observed_instances").and_then(Value::as_array) {
                for inst in insts {
                    let inst_sub = inst
                        .get("subscription_id")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let multi_match = inst
                        .get("observed_subscriptions")
                        .and_then(Value::as_array)
                        .is_some_and(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .any(|s| s.eq_ignore_ascii_case(sub))
                        });
                    if inst_sub.eq_ignore_ascii_case(sub) || multi_match {
                        present_in_sub = true;
                        if let Some(pid) = inst.get("principal_id").and_then(Value::as_str) {
                            if !pid.is_empty() {
                                observed_pids.insert(pid.to_ascii_lowercase());
                            }
                        }
                    }
                }
            }
            if !present_in_sub {
                continue;
            }
            let status = row
                .get("verification_status")
                .and_then(Value::as_str)
                .unwrap_or("");
            let sub_gap = row
                .get("partial_subscription_gaps")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|g| {
                        g.get("subscription_id")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.eq_ignore_ascii_case(sub))
                    })
                });
            let sub_forb = row
                .get("forbidden_hits")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|h| {
                        h.get("scope")
                            .and_then(Value::as_str)
                            .is_some_and(|sc| extract_subscription_from_arm_id(sc).eq_ignore_ascii_case(sub))
                    })
                });
            let sub_esc = row
                .get("scope_escalations")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|e| {
                        let sev = e.get("severity").and_then(Value::as_str).unwrap_or("");
                        matches!(sev, "high" | "medium")
                            && e.get("actual_scope")
                                .and_then(Value::as_str)
                                .is_some_and(|sc| {
                                    extract_subscription_from_arm_id(sc).eq_ignore_ascii_case(sub)
                                })
                    })
                });
            let sub_unexp = row
                .get("unexpected_roles")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|u| {
                        u.get("scope")
                            .and_then(Value::as_str)
                            .is_some_and(|sc| extract_subscription_from_arm_id(sc).eq_ignore_ascii_case(sub))
                    })
                });

            if sub_forb || status == "over_privileged" {
                over_priv_ids += 1;
            } else if sub_esc || status == "scope_escalated" {
                scope_esc_ids += 1;
            } else if sub_gap || status == "missing_roles" {
                missing_ids += 1;
            } else if status == "verified" {
                compliant_ids += 1;
            }
            if sub_unexp {
                unexpected_ids += 1;
            }
        }

        let mut unmatched_high_priv_count = 0usize;
        for u in unmatched_rows {
            let u_sub = u.get("subscription_id").and_then(Value::as_str).unwrap_or("");
            let u_multi = u
                .get("observed_subscriptions")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .any(|s| s.eq_ignore_ascii_case(sub))
                });
            if (u_sub.eq_ignore_ascii_case(sub) || u_multi)
                && u.get("risk_level").and_then(Value::as_str) == Some("critical")
            {
                unmatched_high_priv_count += 1;
            }
        }

        matrix.push(SubscriptionAuditRow {
            subscription_id: sub.clone(),
            role_assignment_count: ra_count,
            role_assignment_limit,
            utilization_pct: util_pct,
            quota_status: quota_status.to_string(),
            observed_mi_count: observed_pids.len(),
            compliant_identities: compliant_ids,
            missing_role_identities: missing_ids,
            over_privileged_identities: over_priv_ids,
            scope_escalated_identities: scope_esc_ids,
            unexpected_role_identities: unexpected_ids,
            unmatched_high_priv_count,
        });
    }

    matrix.sort_by(|a, b| {
        b.over_privileged_identities
            .cmp(&a.over_privileged_identities)
            .then_with(|| b.unmatched_high_priv_count.cmp(&a.unmatched_high_priv_count))
            .then_with(|| b.role_assignment_count.cmp(&a.role_assignment_count))
            .then_with(|| a.subscription_id.cmp(&b.subscription_id))
    });
    matrix
}

pub(super) fn build_role_diff_rows(
    entry: &AzureIdentityEntry,
    actual_assignments: &[(&ObservedRoleAssignment, bool)],
    scope_escalations: &[ScopeEscalationFinding],
    unexpected_roles: &[UnexpectedRoleFinding],
) -> Vec<Value> {
    let mut rows = Vec::new();
    for exp in &entry.expected_roles {
        let matched_ras: Vec<&ObservedRoleAssignment> = actual_assignments
            .iter()
            .filter(|&&(ra, forb)| !forb && role_satisfies_expected(&ra.role_name, &exp.role_name))
            .map(|&(ra, _)| ra)
            .collect();
        let esc_hits: Vec<&ScopeEscalationFinding> = scope_escalations
            .iter()
            .filter(|e| role_satisfies_expected(&e.role_name, &exp.role_name))
            .collect();
        let status = if matched_ras.is_empty() {
            if exp.optional_flag.is_some() {
                "optional_not_assigned"
            } else {
                "missing_required"
            }
        } else if esc_hits
            .iter()
            .any(|e| matches!(e.severity.as_str(), "high" | "medium"))
        {
            "scope_escalated"
        } else {
            "satisfied"
        };
        let actual_scopes: Vec<String> = matched_ras
            .iter()
            .map(|r| r.scope.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        rows.push(json!({
            "kind": "expected",
            "role_name": exp.role_name,
            "expected_scope_kind": exp.scope_kind,
            "optional_flag": exp.optional_flag,
            "purpose_ko": exp.purpose_ko,
            "purpose_en": exp.purpose_en,
            "actual_scopes": actual_scopes,
            "status": status,
        }));
    }
    for &(ra, is_forbidden) in actual_assignments {
        if is_forbidden {
            rows.push(json!({
                "kind": "forbidden",
                "role_name": ra.role_name,
                "expected_scope_kind": "forbidden",
                "optional_flag": null,
                "purpose_ko": "최소 권한 원칙에 따라 명시적으로 금지된 역할입니다.",
                "purpose_en": "Explicitly forbidden by least-privilege separation policy.",
                "actual_scopes": [ra.scope],
                "status": "forbidden",
            }));
        }
    }
    for u in unexpected_roles {
        rows.push(json!({
            "kind": "unexpected",
            "role_name": u.role_name,
            "expected_scope_kind": "unplanned",
            "optional_flag": null,
            "purpose_ko": format!("매니페스트에 선언되지 않은 추가 권한 (위험도: {})", u.severity),
            "purpose_en": format!("Unplanned role not declared in manifest (severity: {})", u.severity),
            "actual_scopes": [u.scope],
            "status": "unexpected",
            "severity": u.severity,
        }));
    }
    rows
}

#[cfg(test)]
mod deployment_identity_audit_tests {
    use super::*;
    use fdai_contracts::azure_identity_manifest::load_embedded_azure_identity_manifest;

    #[test]
    fn scope_escalation_detects_rg_to_sub_widening_without_false_positive_on_kv_vault() -> Result<(), String> {
        let manifest = load_embedded_azure_identity_manifest()?;
        let op_api = manifest
            .identities
            .iter()
            .find(|e| e.id == "operator-api")
            .ok_or_else(|| "operator-api missing".to_string())?;

        let sub_reader = ObservedRoleAssignment {
            principal_id: "pid-op".to_string(),
            principal_type: "ServicePrincipal".to_string(),
            role_definition_id: String::new(),
            role_name: "Reader".to_string(),
            scope: "/subscriptions/11111111-1111-1111-1111-111111111111".to_string(),
            ..Default::default()
        };
        let kv_vault_secret_user = ObservedRoleAssignment {
            principal_id: "pid-op".to_string(),
            principal_type: "ServicePrincipal".to_string(),
            role_definition_id: String::new(),
            role_name: "Key Vault Secrets User".to_string(),
            scope: "/subscriptions/11111111-1111-1111-1111-111111111111/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-fdai".to_string(),
            ..Default::default()
        };
        let log_extra = ObservedRoleAssignment {
            principal_id: "pid-op".to_string(),
            principal_type: "ServicePrincipal".to_string(),
            role_definition_id: String::new(),
            role_name: "Log Analytics Reader".to_string(),
            scope: "/subscriptions/11111111-1111-1111-1111-111111111111".to_string(),
            ..Default::default()
        };

        let pairs = vec![
            (&sub_reader, false),
            (&kv_vault_secret_user, false),
            (&log_extra, false),
        ];
        let escs = evaluate_scope_escalations(op_api, &pairs);
        assert!(
            escs.iter()
                .any(|e| e.role_name == "Reader" && e.severity == "medium"),
            "app_resource_group Reader at subscription root must be flagged as medium escalation"
        );
        let kv_esc = escs
            .iter()
            .find(|e| e.role_name == "Key Vault Secrets User")
            .ok_or_else(|| "kv escalation missing".to_string())?;
        assert_eq!(kv_esc.severity, "low");
        assert!(has_actionable_scope_escalation(&escs));
        assert!(
            !has_actionable_scope_escalation(&[kv_esc.clone()]),
            "low vault-level advisory alone must not cause false-block"
        );

        let unexpected = evaluate_unexpected_roles(op_api, &pairs);
        assert_eq!(unexpected.len(), 1);
        assert_eq!(unexpected[0].role_name, "Log Analytics Reader");
        assert_eq!(unexpected[0].severity, "medium");
        Ok(())
    }

    #[test]
    fn per_subscription_gaps_blocks_cross_subscription_false_green() -> Result<(), String> {
        let manifest = load_embedded_azure_identity_manifest()?;
        let obs = manifest
            .identities
            .iter()
            .find(|e| e.id == "inventory-observer")
            .ok_or_else(|| "inventory-observer missing".to_string())?;

        let sub_a_reader = ObservedRoleAssignment {
            principal_id: "pid-inv".to_string(),
            role_name: "Reader".to_string(),
            scope: "/subscriptions/aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa".to_string(),
            ..Default::default()
        };
        let sub_b_mon = ObservedRoleAssignment {
            principal_id: "pid-inv".to_string(),
            role_name: "Monitoring Reader".to_string(),
            scope: "/subscriptions/bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb".to_string(),
            ..Default::default()
        };
        let gaps = evaluate_per_subscription_gaps(obs, &[(&sub_a_reader, false), (&sub_b_mon, false)]);
        assert_eq!(
            gaps.len(),
            1,
            "sub_a satisfies required Reader while sub_b lacks required Reader"
        );
        assert_eq!(
            gaps[0].subscription_id,
            "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb"
        );
        assert!(gaps[0].missing_roles.iter().any(|r| r == "Reader"));

        let mut dual_req = obs.clone();
        for exp in &mut dual_req.expected_roles {
            if exp.role_name == "Monitoring Reader" {
                exp.optional_flag = None;
            }
        }
        let dual_gaps =
            evaluate_per_subscription_gaps(&dual_req, &[(&sub_a_reader, false), (&sub_b_mon, false)]);
        assert_eq!(
            dual_gaps.len(),
            2,
            "when both Reader and Monitoring Reader are required, neither subscription is compliant"
        );
        Ok(())
    }

    #[test]
    fn readiness_verdict_blocks_on_unmatched_contributor_and_produces_stable_digest() {
        let (risk, high) = classify_unmatched_mi_risk(&[
            "AcrPull".to_string(),
            "Contributor".to_string(),
        ]);
        assert_eq!(risk, "critical");
        assert_eq!(high, vec!["Contributor".to_string()]);

        let inp = ReadinessInputs {
            effective_mode: "live".to_string(),
            db_measured: true,
            manifest_digest: "abc123".to_string(),
            last_synced_at_utc: Some("2026-12-17T00:00:00Z".to_string()),
            age_seconds: Some(120),
            unmatched_high_priv_count: 1,
            max_subscription_util_pct: 1.6,
            max_subscription_role_assignments: 65,
            role_assignment_limit: 4000,
            ..Default::default()
        };
        let r1 = evaluate_deployment_readiness(&inp);
        let r2 = evaluate_deployment_readiness(&inp);
        assert_eq!(r1.readiness_verdict, "BLOCK");
        assert_eq!(r1.evidence_freshness.freshness_status, "fresh");
        assert_eq!(r1.audit_digest_sha256, r2.audit_digest_sha256);
        assert_eq!(r1.audit_digest_sha256.len(), 64);
        assert!(r1.posture_score_100 <= 80);
    }
}
