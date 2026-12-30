// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Extended-tier Entra directory evaluators (`fdai.mon.ex-13`..`ex-15`) on `AuditLogs` events.
//!
//! Failed changes are ignored. An event whose result, role, or parties are missing is `Abstained`
//! with a reason, never reported as a violation or as compliant.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde::{Deserialize, Serialize};

use super::{
    MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryMonitoringPolicy,
    MandatoryNotificationChannel, MandatoryPriority, TEN_MINUTES_MS,
};

/// One Entra `AuditLogs` record reduced to the fields `ex-13`..`ex-15` need.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EntraDirectoryAuditEvent {
    pub timestamp_ms: i64,
    /// `OperationName`, any casing.
    pub operation: String,
    /// `Result` (`success` / `failure` / `timeout`).
    pub result: String,
    /// `ResultReason`; Temporary Access Pass registrations are recognized here.
    pub result_reason: String,
    /// Initiating user principal name, or application name.
    pub actor: String,
    pub actor_ip: String,
    /// Object ID of the changed user, role member, or domain.
    pub target_id: String,
    /// User principal name of the target when available (compared with `actor`), else its name.
    pub target_name: String,
    /// Directory role display name for role assignments (`Role.DisplayName` in the modified
    /// properties, or the `Role` target of a PIM record); surrounding JSON quotes are tolerated.
    pub role_name: String,
}

const ROLE_ASSIGNMENT_OPS: [&str; 3] = [
    "add member to role",
    "add eligible member to role",
    "add scoped member to role",
];
/// Removals, PIM self-activation, and request-lifecycle records are not role grants. A completed
/// PIM assignment has its own `... completed (permanent)` record, which is evaluated.
const ROLE_ASSIGNMENT_EXCLUDED: [&str; 6] = [
    "remove",
    "activation",
    "request",
    "denied",
    "cancel",
    "expired",
];

/// Application name Entra records when PIM writes the underlying directory role membership.
const PIM_SERVICE_ACTOR: &str = "ms-pim";

const ADMIN_MFA_OPS: [&str; 2] = [
    "admin registered security info",
    "admin updated security info",
];
const USER_MFA_OP: &str = "user registered security info";
const TAP_MARKERS: [&str; 2] = ["temporary access pass", "temporaryaccesspass"];

const TRUST_CHANGE_OPS: [&str; 5] = [
    "set domain authentication",
    "set federation settings on domain",
    "cross-tenant access setting",
    "cross-tenant access policy",
    "cross-tenant synchronization",
];

/// Legacy directory role names still written to `AuditLogs`, mapped to the current names.
const LEGACY_ROLE_NAMES: [(&str, &str); 5] = [
    ("company administrator", "global administrator"),
    ("exchange service administrator", "exchange administrator"),
    (
        "sharepoint service administrator",
        "sharepoint administrator",
    ),
    ("intune service administrator", "intune administrator"),
    ("user account administrator", "user administrator"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuditOutcome {
    Success,
    Failure,
    Unknown,
}

fn audit_outcome(result: &str) -> AuditOutcome {
    match result.trim().to_ascii_lowercase().as_str() {
        "success" | "succeeded" => AuditOutcome::Success,
        "failure" | "failed" | "timeout" | "error" => AuditOutcome::Failure,
        _ => AuditOutcome::Unknown,
    }
}

/// Role name in current lowercase form, or `None` when missing or only an unresolved role ID.
fn normalized_role_name(raw: &str) -> Option<String> {
    let name = raw
        .trim_matches(|c: char| c.is_whitespace() || c == '"' || c == '\\')
        .to_ascii_lowercase();
    if name.is_empty() || name == "null" || is_guid(&name) {
        return None;
    }
    let current = LEGACY_ROLE_NAMES
        .iter()
        .find(|(legacy, _)| *legacy == name)
        .map_or(name.as_str(), |(_, current)| *current);
    Some(current.to_string())
}

fn is_guid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Evaluates `ex-13`, `ex-14`, and `ex-15`.
pub fn evaluate_entra_directory_rules(
    events: &[EntraDirectoryAuditEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let privileged_roles = policy.effective_privileged_directory_roles();
    for ev in events {
        let outcome = audit_outcome(&ev.result);
        if outcome == AuditOutcome::Failure {
            continue;
        }
        let op = ev.operation.trim().to_ascii_lowercase();
        if ROLE_ASSIGNMENT_OPS.iter().any(|m| op.contains(m))
            && !ROLE_ASSIGNMENT_EXCLUDED.iter().any(|m| op.contains(m))
        {
            evaluate_role_assignment(ev, &op, outcome, &privileged_roles, events, out);
        } else if ADMIN_MFA_OPS.iter().any(|m| op.contains(m)) || op.contains(USER_MFA_OP) {
            evaluate_mfa_registration(ev, &op, outcome, out);
        } else if TRUST_CHANGE_OPS.iter().any(|m| op.contains(m)) {
            if outcome == AuditOutcome::Unknown {
                out.push(abstained(
                    "fdai.mon.ex-15",
                    ev,
                    target_label(ev),
                    "audit_result_missing",
                ));
            } else {
                out.push(violated(
                    "fdai.mon.ex-15",
                    ev,
                    target_label(ev),
                    format!(
                        "Domain federation or cross-tenant trust changed (`{}`)",
                        ev.operation
                    ),
                    format!(
                        "도메인 페더레이션 또는 테넌트 간 신뢰 설정이 변경되었습니다 (`{}`).",
                        ev.operation
                    ),
                    Vec::new(),
                ));
            }
        }
    }
}

fn evaluate_role_assignment(
    ev: &EntraDirectoryAuditEvent,
    op: &str,
    outcome: AuditOutcome,
    privileged_roles: &[String],
    batch: &[EntraDirectoryAuditEvent],
    out: &mut Vec<MandatoryControlFinding>,
) {
    // PIM writes a second plain membership record as `MS-PIM` for every activation. The PIM record
    // itself decides; without one the name alone proves nothing (any app can use it), so abstain.
    if !op.contains("pim") && ev.actor.trim().eq_ignore_ascii_case(PIM_SERVICE_ACTOR) {
        if !has_nearby_pim_record(ev, batch) {
            out.push(abstained(
                "fdai.mon.ex-13",
                ev,
                target_label(ev),
                "pim_record_missing",
            ));
        }
        return;
    }
    let Some(role) = normalized_role_name(&ev.role_name) else {
        out.push(abstained(
            "fdai.mon.ex-13",
            ev,
            target_label(ev),
            "role_name_missing",
        ));
        return;
    };
    if !privileged_roles
        .iter()
        .any(|p| normalized_role_name(p).is_some_and(|p| p == role))
    {
        return;
    }
    // The role is part of the target so two grants to one user are never merged as duplicates.
    let target = format!("entra/directory-role/{role}/member/{}", target_label(ev));
    if outcome == AuditOutcome::Unknown {
        out.push(abstained(
            "fdai.mon.ex-13",
            ev,
            target,
            "audit_result_missing",
        ));
        return;
    }
    out.push(violated(
        "fdai.mon.ex-13",
        ev,
        target,
        format!("Privileged Entra directory role `{role}` assigned"),
        format!("Entra 관리자 역할(`{role}`)이 부여되었습니다."),
        vec![format!("role_name={role}")],
    ));
}

fn has_nearby_pim_record(
    ev: &EntraDirectoryAuditEvent,
    batch: &[EntraDirectoryAuditEvent],
) -> bool {
    batch.iter().any(|other| {
        let op = other.operation.to_ascii_lowercase();
        op.contains("pim")
            && op.contains("member to role")
            && other.timestamp_ms.abs_diff(ev.timestamp_ms) <= TEN_MINUTES_MS.unsigned_abs()
    })
}

fn evaluate_mfa_registration(
    ev: &EntraDirectoryAuditEvent,
    op: &str,
    outcome: AuditOutcome,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let reason_lc = ev.result_reason.to_ascii_lowercase();
    let temporary_access_pass = TAP_MARKERS.iter().any(|m| reason_lc.contains(m));
    if !temporary_access_pass {
        if op.contains(USER_MFA_OP) {
            return;
        }
        let actor = ev.actor.trim();
        let targets = [ev.target_id.trim(), ev.target_name.trim()];
        if actor.is_empty() || targets.iter().all(|t| t.is_empty()) {
            out.push(abstained(
                "fdai.mon.ex-14",
                ev,
                target_label(ev),
                "actor_or_target_missing",
            ));
            return;
        }
        if targets.iter().any(|t| t.eq_ignore_ascii_case(actor)) {
            return;
        }
    }
    if outcome == AuditOutcome::Unknown {
        out.push(abstained(
            "fdai.mon.ex-14",
            ev,
            target_label(ev),
            "audit_result_missing",
        ));
        return;
    }
    let (title_en, title_ko) = if temporary_access_pass {
        (
            String::from("Temporary Access Pass registered for a user"),
            String::from("사용자에게 임시 액세스 패스(TAP)가 등록되었습니다."),
        )
    } else {
        (
            String::from("Admin registered or changed another user's MFA method"),
            String::from("관리자가 다른 사용자의 MFA 수단을 등록·변경했습니다."),
        )
    };
    out.push(violated(
        "fdai.mon.ex-14",
        ev,
        target_label(ev),
        title_en,
        title_ko,
        vec![format!("temporary_access_pass={temporary_access_pass}")],
    ));
}

fn target_label(ev: &EntraDirectoryAuditEvent) -> String {
    [ev.target_name.trim(), ev.target_id.trim()]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

fn violated(
    control_id: &str,
    ev: &EntraDirectoryAuditEvent,
    target_resource: String,
    title_en: String,
    title_ko: String,
    extra_evidence: Vec<String>,
) -> MandatoryControlFinding {
    let priority = MandatoryPriority::High;
    let mut evidence = vec![
        format!("operation={}", ev.operation),
        format!("target_id={}", ev.target_id),
    ];
    evidence.extend(extra_evidence);
    MandatoryControlFinding {
        control_id: control_id.to_string(),
        priority,
        severity: priority.to_attack_path_severity(),
        channel: priority.default_channel(),
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Violated,
        actor: ev.actor.clone(),
        source_ip: ev.actor_ip.clone(),
        target_resource,
        subscription_id: String::new(),
        event_time_ms: ev.timestamp_ms,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    }
}

fn abstained(
    control_id: &str,
    ev: &EntraDirectoryAuditEvent,
    target_resource: String,
    reason: &str,
) -> MandatoryControlFinding {
    MandatoryControlFinding {
        priority: MandatoryPriority::Medium,
        severity: AttackPathSeverity::Medium,
        channel: MandatoryNotificationChannel::TeamsOnly,
        status: MandatoryEvaluationStatus::Abstained,
        ..violated(
            control_id,
            ev,
            target_resource,
            format!(
                "Entra directory change `{}` could not be judged ({reason})",
                ev.operation
            ),
            format!(
                "Entra 디렉터리 변경(`{}`)에 필요한 정보가 없어 판단을 보류합니다 ({reason}).",
                ev.operation
            ),
            vec![format!("abstain_reason={reason}")],
        )
    }
}
