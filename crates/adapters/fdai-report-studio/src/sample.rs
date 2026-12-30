// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented facts for the preview and the tests.
//!
//! Nothing here comes from a real environment. Addresses are from the documentation ranges, names say
//! `example`, and the investigation part is in `fdai.breach-investigation.v1`, as Core will deliver it.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::investigation::{self, Overlay};
use crate::model::*;
use crate::StudioError;

const KST: i64 = 9 * 3600;

/// A moment in December or November 2026, Korean time.
fn at(month: i64, day: i64, hour: i64, minute: i64) -> Unix {
    // 2026-11-01 is day 20758 since 1970-01-01.
    let base = if month == 11 { 20_758 } else { 20_788 };
    (base + day - 1) * 86_400 + hour * 3600 + minute * 60 - KST
}

fn sub_guid(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn sentence(code: &str, v: &BTreeMap<String, String>, l: Locale) -> Option<String> {
    let (en, ko) = match code {
        "keys_read" => ("The access keys of {resource} were read {count} times.", "{resource}의 접근 키를 {count}번 읽었습니다."),
        "new_network" => ("The app had never signed in from {ip} before.", "이 앱이 {ip} 주소에서 로그인한 기록은 처음입니다."),
        "secret_in_build_log" => ("The app secret stood in a build log that people outside the team could open.", "앱의 비밀 값이 팀 밖에서도 열 수 있는 빌드 로그에 남아 있었습니다."),
        "one_actor" => ("One person is likely behind all of it, because the address and the time fit.", "주소와 시간이 이어져 한 사람이 한 일로 보입니다."),
        "role_given" => ("The role {role} was given to {to}.", "{to} 앱에 {role} 역할을 줬습니다."),
        "new_app" => ("{to} was created {minutes} minutes earlier.", "{to} 앱은 그보다 {minutes}분 전에 만들어졌습니다."),
        "role_still_there" => ("The role is still there at the report date.", "보고 시점에도 이 역할이 남아 있습니다."),
        "link_issued" => ("A download link to the disk was issued for {hours} hours.", "디스크를 내려받을 수 있는 링크를 {hours}시간 동안 열었습니다."),
        "link_expired" => ("The link expired and was not issued again.", "링크는 만료됐고 다시 열리지 않았습니다."),
        "refused" => ("Azure refused all {count} requests.", "{count}번 요청했지만 Azure가 모두 거부했습니다."),
        "scheduled" => ("It runs at the same hour each week and comes from the address of the patch system.", "매주 같은 시각에 실행되고, 패치 시스템 주소에서 왔습니다."),
        "change_ticket" => ("The change list of the operations team holds the same machines.", "운영팀의 변경 목록에 같은 서버가 있습니다."),
        "backup_pattern" => ("The backup service opened links {count} times, each for its own backup.", "백업 서비스가 백업할 때마다 링크를 열었고 모두 {count}번입니다."),
        "failed_then_ok" => ("{failed} failed sign-ins were followed by one success.", "로그인에 {failed}번 실패한 뒤 한 번 성공했습니다."),
        "no_mfa" => ("The sign-in passed without a second factor.", "두 번째 인증 없이 로그인됐습니다."),
        "maybe_guessed" => ("The password may have been guessed.", "비밀번호를 추측해 맞혔을 가능성이 있습니다."),
        "bulk" => ("{count} secrets were read within {minutes} minutes.", "{minutes}분 동안 비밀 값 {count}개를 읽었습니다."),
        "maybe_migration" => ("It may be a move of settings, but no plan for it was found.", "설정을 옮기는 작업일 수 있지만 계획 기록을 찾지 못했습니다."),
        "no_mfa_policy" => ("No policy asked this account for a second factor.", "이 계정에 두 번째 인증을 요구하는 정책이 없었습니다."),
        "no_storage_logs" => ("Access logs of storage are off, so a download can be neither confirmed nor excluded.", "저장소 접근 기록이 꺼져 있어 파일을 내려받았는지 알 수 없습니다."),
        "no_vault_logs" => ("Audit logs of this vault are on for part of the period only.", "이 키 저장소의 감사 기록은 기간의 일부만 있습니다."),
        _ => return None,
    };
    let mut s = l.t(en, ko).to_string();
    for (k, val) in v {
        s = s.replace(&format!("{{{k}}}"), val);
    }
    Some(s)
}

/// The investigation part, in the format that Core delivers.
#[must_use]
pub fn investigation_json() -> Value {
    let ms = |t: Unix| t * 1000;
    let rid = |sub: u32, kind: &str, name: &str| {
        format!("/subscriptions/{}/resourceGroups/rg-example/providers/{kind}/{name}", sub_guid(sub))
    };
    let app = json!({"id": "deploy-bot-example", "name": "deploy-bot-example", "kind": "service_principal"});
    // fdai-ignore: fdai-ql/iam-azure-role-owner-subscription-scope reason=invented sample of a report, it assigns nothing
    let ptr = |source: &str, op: &str, out: &str, a: Unix, z: Unix, n: u32| {
        json!({"source": source, "operation": op, "outcome": out, "first_ms": ms(a), "last_ms": ms(z), "count": n})
    };
    let (d, ip) = (18, "203.0.113.24");
    json!({
        "schema": investigation::SCHEMA,
        "generated_at_ms": ms(at(12, 1, 9, 0)),
        "looked_back_to_ms": ms(at(11, 1, 0, 0)),
        "incomplete": false,
        "cases": [
            {"id": "case-key", "topic": "secret_exposure", "verdict": "confirmed_breach", "certainty": "fact",
             "subscription_id": sub_guid(1), "resource_id": rid(1, "Microsoft.Storage/storageAccounts", "stexampleorders"),
             "actor": app, "source_ips": [ip], "first_ms": ms(at(11, d, 2, 14)), "last_ms": ms(at(11, d, 2, 31)),
             "succeeded": 7, "refused": 0,
             "reasons": [
                {"code": "secret_in_build_log", "certainty": "fact", "at_ms": ms(at(11, d, 8, 40))},
                {"code": "new_network", "certainty": "fact", "at_ms": ms(at(11, d, 2, 14)), "values": {"ip": ip}},
                {"code": "keys_read", "certainty": "fact", "at_ms": ms(at(11, d, 2, 22)), "values": {"resource": "stexampleorders", "count": "2"}},
                {"code": "one_actor", "certainty": "estimate"}],
             "why_allowed": {"state": "explained", "checked_at_ms": ms(at(12, 1, 8, 0)), "ways": [
                {"role": "Contributor", "assignment_id": "a1", "scope": format!("/subscriptions/{}", sub_guid(1)),
                 "through_group": false, "inherited": true, "granted_at_ms": ms(at(11, 1, 0, 0) - 420 * 86_400)}], "notes": []},
             "remediation": {"state": "partial", "steps": []},
             "unknowns": ["no_storage_logs"],
             "evidence": [
                ptr("entra_sign_in", "Service principal sign-in", "success", at(11, d, 2, 14), at(11, d, 2, 14), 1),
                ptr("activity_log", "Microsoft.Storage/storageAccounts/listKeys/action", "success", at(11, d, 2, 22), at(11, d, 2, 31), 2),
                ptr("code_scan", "Secret found in a build log", "found", at(11, d, 8, 40), at(11, d, 8, 40), 1)],
             "history": []},
            {"id": "case-role", "topic": "role_assignment", "verdict": "confirmed_breach", "certainty": "fact",
             "subscription_id": sub_guid(1), "resource_id": rid(1, "Microsoft.Authorization/roleAssignments", "sync-helper-example"),
             "actor": app, "source_ips": [ip], "first_ms": ms(at(11, d, 2, 47)), "last_ms": ms(at(11, d, 2, 47)),
             "succeeded": 1, "refused": 0,
             "reasons": [
                {"code": "role_given", "certainty": "fact", "at_ms": ms(at(11, d, 2, 47)), "values": {"role": "Reader", "to": "sync-helper-example"}},
                {"code": "new_app", "certainty": "fact", "at_ms": ms(at(11, d, 2, 39)), "values": {"to": "sync-helper-example", "minutes": "8"}},
                {"code": "role_still_there", "certainty": "fact", "at_ms": ms(at(12, 1, 8, 0))}],
             "why_allowed": {"state": "explained", "checked_at_ms": ms(at(12, 1, 8, 0)), "ways": [
                {"role": "User Access Administrator", "assignment_id": "a2", "scope": format!("/subscriptions/{}", sub_guid(1)),
                 "through_group": true, "inherited": true, "granted_at_ms": ms(at(11, 1, 0, 0) - 96 * 86_400)}], "notes": []},
             "remediation": {"state": "open", "steps": []}, "unknowns": [],
             "evidence": [
                ptr("entra_audit", "Add application", "success", at(11, d, 2, 39), at(11, d, 2, 39), 1),
                ptr("activity_log", "Microsoft.Authorization/roleAssignments/write", "success", at(11, d, 2, 47), at(11, d, 2, 47), 1),
                ptr("role_assignments", "Role assignment read", "success", at(12, 1, 8, 0), at(12, 1, 8, 0), 1)],
             "history": []},
            {"id": "case-disk", "topic": "temporary_access", "verdict": "confirmed_breach", "certainty": "fact",
             "subscription_id": sub_guid(1), "resource_id": rid(1, "Microsoft.Compute/disks", "disk-example-app01"),
             "actor": app, "source_ips": [ip], "first_ms": ms(at(11, d, 3, 5)), "last_ms": ms(at(11, d, 4, 5)),
             "succeeded": 1, "refused": 0,
             "reasons": [
                {"code": "link_issued", "certainty": "fact", "at_ms": ms(at(11, d, 3, 5)), "values": {"hours": "1"}},
                {"code": "link_expired", "certainty": "fact", "at_ms": ms(at(11, d, 4, 5))}],
             "why_allowed": {"state": "explained", "checked_at_ms": ms(at(12, 1, 8, 0)), "ways": [
                {"role": "Contributor", "assignment_id": "a1", "scope": format!("/subscriptions/{}", sub_guid(1)),
                 "through_group": false, "inherited": true, "granted_at_ms": ms(at(11, 1, 0, 0) - 420 * 86_400)}], "notes": []},
             "remediation": {"state": "done", "steps": []}, "unknowns": ["no_storage_logs"],
             "evidence": [
                ptr("activity_log", "Microsoft.Compute/disks/beginGetAccess/action", "success", at(11, d, 3, 5), at(11, d, 3, 5), 1),
                ptr("resource_inventory", "Disk state read", "success", at(11, d, 4, 5), at(11, d, 4, 5), 1)],
             "history": []},
            {"id": "case-refused", "topic": "secret_exposure", "verdict": "attempt", "certainty": "fact",
             "subscription_id": sub_guid(1), "resource_id": rid(1, "Microsoft.KeyVault/vaults", "kv-example-prod"),
             "actor": app, "source_ips": [ip], "first_ms": ms(at(11, d, 2, 52)), "last_ms": ms(at(11, d, 3, 1)),
             "succeeded": 0, "refused": 14,
             "reasons": [{"code": "refused", "certainty": "fact", "at_ms": ms(at(11, d, 2, 55)), "values": {"count": "14"}}],
             "remediation": {"state": "not_needed", "steps": []}, "unknowns": [],
             "evidence": [ptr("vault_audit", "SecretList", "refused", at(11, d, 2, 52), at(11, d, 3, 1), 14)], "history": []},
            {"id": "case-signin", "topic": "unfamiliar_sign_in", "verdict": "suspected", "certainty": "estimate",
             "subscription_id": sub_guid(3), "resource_id": "/tenants/example/users/partner07@example.com",
             "actor": {"id": "partner07@example.com", "name": "partner07@example.com", "kind": "user"},
             "source_ips": ["198.51.100.77"], "first_ms": ms(at(11, 9, 23, 2)), "last_ms": ms(at(11, 9, 23, 41)),
             "succeeded": 1, "refused": 38,
             "reasons": [
                {"code": "failed_then_ok", "certainty": "fact", "at_ms": ms(at(11, 9, 23, 41)), "values": {"failed": "38"}},
                {"code": "no_mfa", "certainty": "fact", "at_ms": ms(at(11, 9, 23, 41))},
                {"code": "maybe_guessed", "certainty": "estimate"}],
             "why_allowed": {"state": "explained", "checked_at_ms": ms(at(12, 1, 8, 0)), "ways": [], "notes": ["no_mfa_policy"]},
             "remediation": {"state": "open", "steps": []}, "unknowns": [],
             "evidence": [
                ptr("entra_sign_in", "User sign-in", "failure", at(11, 9, 23, 2), at(11, 9, 23, 40), 38),
                ptr("entra_sign_in", "User sign-in", "success", at(11, 9, 23, 41), at(11, 9, 23, 41), 1)],
             "history": [{"at_ms": ms(at(11, 24, 10, 0)), "field": "verdict", "from": "presumed_normal", "to": "suspected",
                          "was_wrong": true, "because": ["failed_then_ok"]}]},
            {"id": "case-patch", "topic": "remote_command", "verdict": "presumed_normal", "certainty": "estimate", "normal_reason": "automation",
             "subscription_id": sub_guid(2), "resource_id": rid(2, "Microsoft.Compute/virtualMachines", "vm-example-batch"),
             "actor": {"id": "patch-runner-example", "name": "patch-runner-example", "kind": "managed_identity"},
             "source_ips": ["192.0.2.10"], "first_ms": ms(at(11, 4, 3, 0)), "last_ms": ms(at(11, 25, 3, 20)),
             "succeeded": 96, "refused": 0,
             "reasons": [
                {"code": "scheduled", "certainty": "estimate"},
                {"code": "change_ticket", "certainty": "estimate"}],
             "remediation": {"state": "not_needed", "steps": []}, "unknowns": [],
             "evidence": [ptr("activity_log", "Microsoft.Compute/virtualMachines/runCommand/action", "success", at(11, 4, 3, 0), at(11, 25, 3, 20), 96)],
             "history": [{"at_ms": ms(at(11, 20, 10, 0)), "field": "verdict", "from": "suspected", "to": "presumed_normal",
                          "was_wrong": true, "because": ["scheduled"]}]},
            {"id": "case-backup", "topic": "temporary_access", "verdict": "presumed_normal", "certainty": "estimate", "normal_reason": "backup",
             "subscription_id": sub_guid(2), "resource_id": rid(2, "Microsoft.Compute/disks", "disk-example-files"),
             "actor": {"id": "backup-service-example", "name": "backup-service-example", "kind": "service_principal"},
             "source_ips": ["192.0.2.20"], "first_ms": ms(at(11, 1, 1, 0)), "last_ms": ms(at(11, 30, 1, 10)),
             "succeeded": 310, "refused": 0,
             "reasons": [{"code": "backup_pattern", "certainty": "estimate", "values": {"count": "310"}}],
             "remediation": {"state": "not_needed", "steps": []}, "unknowns": [],
             "evidence": [ptr("activity_log", "Microsoft.Compute/disks/beginGetAccess/action", "success", at(11, 1, 1, 0), at(11, 30, 1, 10), 310)],
             "history": []},
            {"id": "case-bulk", "topic": "bulk_read", "verdict": "needs_review", "certainty": "estimate",
             "subscription_id": sub_guid(4), "resource_id": rid(4, "Microsoft.KeyVault/vaults", "kv-example-data"),
             "actor": {"id": "analyst11@example.com", "name": "analyst11@example.com", "kind": "user"},
             "source_ips": ["192.0.2.31"], "first_ms": ms(at(11, 26, 16, 10)), "last_ms": ms(at(11, 26, 16, 22)),
             "succeeded": 64, "refused": 0,
             "reasons": [
                {"code": "bulk", "certainty": "fact", "at_ms": ms(at(11, 26, 16, 15)), "values": {"count": "64", "minutes": "12"}},
                {"code": "maybe_migration", "certainty": "estimate"}],
             "why_allowed": {"state": "explained", "checked_at_ms": ms(at(12, 1, 8, 0)), "ways": [
                {"role": "Key Vault Secrets User", "assignment_id": "a3", "scope": rid(4, "Microsoft.KeyVault/vaults", "kv-example-data"),
                 "through_group": true, "inherited": false, "granted_at_ms": ms(at(11, 12, 9, 0))}], "notes": []},
             "remediation": {"state": "open", "steps": []}, "unknowns": ["no_vault_logs"],
             "evidence": [ptr("vault_audit", "SecretGet", "success", at(11, 26, 16, 10), at(11, 26, 16, 22), 64)], "history": []}
        ],
        "coverage": [
            {"source": "activity_log", "state": "observed"}, {"source": "entra_sign_in", "state": "partial"},
            {"source": "entra_audit", "state": "observed"}, {"source": "storage_access", "state": "not_connected"},
            {"source": "vault_audit", "state": "partial"}, {"source": "role_assignments", "state": "observed"},
            {"source": "resource_inventory", "state": "observed"}, {"source": "code_scan", "state": "observed"}
        ]
    })
}

const SOURCES: [&str; 8] = [
    "activity_log", "entra_sign_in", "entra_audit", "storage_access", "vault_audit", "role_assignments",
    "resource_inventory", "code_scan",
];

fn source_id(code: &str) -> String {
    let i = SOURCES.iter().position(|s| *s == code).map_or(0, |i| i + 1);
    format!("Q-{i:02}")
}

/// A complete invented report with about `rows` activity rows.
///
/// # Errors
/// Fails only when this module and the reader of the investigation format disagree.
#[allow(clippy::too_many_lines)]
pub fn bundle(l: Locale, audience: Audience, rows: usize) -> Result<ReportBundle, StudioError> {
    let s = |en: &'static str, ko: &'static str| l.t(en, ko).to_string();
    let tenant = |n: u32, name: &str| Tenant { id: format!("T-{n:02}"), name: name.into() };
    let sub = |n: u32, t: u32, name: &str, purpose: String, count: u32| Subscription {
        id: format!("S-{n:02}"), tenant: format!("T-{t:02}"), name: name.into(), azure_id: sub_guid(n), purpose, resources: Some(count),
    };
    let mut b = ReportBundle {
        meta: Meta {
            report_id: "RPT-2026-11".into(),
            title: s("Cloud operations and security report", "클라우드 운영·보안 보고서"),
            organization: "Example Corp".into(),
            locale: l,
            audience,
            period_from: at(11, 1, 0, 0),
            period_to: at(12, 1, 0, 0),
            generated_at: at(12, 1, 9, 0),
            utc_offset_minutes: 540,
            utc_offset_label: "KST".into(),
            sample: true,
            masked: false,
        },
        tenants: vec![tenant(1, "example-main"), tenant(2, "example-partner"), tenant(3, "example-data")],
        subscriptions: vec![
            sub(1, 1, "sub-example-prod", s("Order service", "주문 서비스"), 214),
            sub(2, 1, "sub-example-shared", s("Shared services", "공용 서비스"), 131),
            sub(3, 2, "sub-example-partner", s("Partner work", "협력사 작업"), 58),
            sub(4, 3, "sub-example-data", s("Data analysis", "데이터 분석"), 97),
            sub(5, 3, "sub-example-ai", s("AI experiments", "AI 실험"), 41),
            sub(6, 1, "sub-example-dev", s("Development", "개발"), 76),
        ],
        principals: Vec::new(),
        ai_keys: Vec::new(),
        findings: Vec::new(),
        actions: Vec::new(),
        incidents: Vec::new(),
        activities: Vec::new(),
        sources: Vec::new(),
        glossary: Vec::new(),
        gaps: Vec::new(),
        hidden_names: Vec::new(),
        history: Vec::new(),
        previous: None,
    };
    let kinds = [s("App", "앱"), s("User", "사용자"), s("Managed identity", "관리 ID")];
    let who = |n: u32, t: u32, name: &str, kind: usize, roles: &str, verdict, state: String, reason: String| Principal {
        id: format!("U-{n:02}"), tenant: format!("T-{t:02}"), name: name.into(), kind: kinds[kind].clone(),
        roles: roles.into(), verdict, state, reason, evidence: Vec::new(),
    };
    b.principals = vec![
        who(1, 1, "deploy-bot-example", 0, "Contributor, User Access Administrator", Verdict::Confirmed,
            s("Disabled, secret deleted", "사용 중지, 비밀 값 삭제"), s("Used from an unknown address with its leaked secret", "유출된 비밀 값으로 미확인 주소에서 사용됨")),
        who(2, 1, "sync-helper-example", 0, "Reader", Verdict::Confirmed,
            s("Active", "사용 가능"), s("Created during the incident and still holds its role", "사건 중에 만들어졌고 역할이 남아 있음")),
        who(3, 2, "partner07@example.com", 1, "Reader", Verdict::Suspected,
            s("Active, sessions ended", "사용 가능, 세션 종료"), s("Success after many failed sign-ins, without a second factor", "여러 번 실패한 뒤 두 번째 인증 없이 성공")),
        who(4, 3, "analyst11@example.com", 1, "Key Vault Secrets User", Verdict::NeedsReview,
            s("Active", "사용 가능"), s("Read many secrets in a short time", "짧은 시간에 비밀 값을 많이 읽음")),
        who(5, 1, "patch-runner-example", 2, "Virtual Machine Contributor", Verdict::Normal,
            s("Active", "사용 가능"), s("Weekly patch work", "매주 하는 패치 작업")),
        who(6, 1, "backup-service-example", 0, "Disk Backup Reader", Verdict::Normal,
            s("Active", "사용 가능"), s("Daily backup", "매일 하는 백업")),
        who(7, 1, "ops-lead@example.com", 1, "Owner", Verdict::Normal,
            s("Active", "사용 가능"), s("Responded to the incident", "사건에 대응함")),
        who(8, 1, "app-orders-example", 2, "Storage Blob Data Contributor", Verdict::Normal,
            s("Active", "사용 가능"), s("Regular service traffic", "평소 서비스 호출")),
    ];

    // The rows of the cases, the rows of other checks and the regular traffic.
    let report: investigation::Report = serde_json::from_value(investigation_json())?;
    let ov = |f: &str, p, title: String, plain: String, actions: &[&str]| Overlay {
        finding: f.into(), priority: p, title, plain, state: FindingState::Open,
        actions: actions.iter().map(|a| (*a).to_string()).collect(),
    };
    let overlays: BTreeMap<String, Overlay> = [
        ("case-key", ov("F-001", Priority::P1,
            s("A leaked app secret was used to read storage keys", "유출된 앱 비밀 값으로 저장소 키를 읽음"),
            s("Someone outside used the secret of a deployment app and read the keys to the order storage. One of the two keys still works.",
              "외부에서 배포 앱의 비밀 값을 써서 주문 저장소의 키를 읽었습니다. 키 두 개 가운데 하나는 교체 전입니다."),
            &["A-001", "A-002", "A-003"])),
        ("case-role", ov("F-002", Priority::P1,
            s("An app made during the incident still has access", "사건 중에 만들어진 앱의 권한이 남아 있음"),
            s("The app created during the incident can still read the production subscription. The removal was reported as done, but the role is still there.",
              "사건 중에 만들어진 앱이 운영 구독을 읽을 수 있습니다. 회수 완료로 보고됐으나 기록에 역할이 남아 있습니다."),
            &["A-004"])),
        ("case-disk", ov("F-003", Priority::P2,
            s("A server disk was open for download for one hour", "서버 디스크를 한 시간 동안 내려받을 수 있었음"),
            s("A link to copy a production disk was open for one hour. The logs that would show a download are off.",
              "운영 서버 디스크를 복사할 수 있는 링크가 한 시간 열려 있었습니다. 내려받았는지 보여 줄 기록은 꺼져 있습니다."),
            &["A-005"])),
        ("case-refused", ov("F-004", Priority::P4,
            s("Reading the key vault was tried and refused", "키 저장소 읽기 시도가 차단됨"),
            s("The same app tried to list the secrets of the production vault. Azure refused every request.",
              "같은 앱이 운영 키 저장소의 목록을 읽으려 했지만 Azure가 모두 거부했습니다."), &[])),
        ("case-signin", ov("F-005", Priority::P2,
            s("A partner account signed in after many failures", "협력사 계정이 여러 번 실패한 뒤 로그인됨"),
            s("A partner account was opened after 38 failures and without a second factor. The last report judged it as normal.",
              "협력사 계정이 38번 실패한 뒤 두 번째 인증 없이 열렸습니다. 지난 보고서는 정상으로 봤습니다."), &["A-006"])),
        ("case-patch", ov("F-006", Priority::P4,
            s("Remote commands at night are the weekly patch work", "새벽 원격 명령은 매주 하는 패치 작업"),
            s("The last report suspected these commands. They fit the patch plan in time, address and machines.",
              "지난 보고서에서 의심으로 분류한 명령입니다. 시각, 주소, 대상 서버가 패치 계획과 맞습니다."), &[])),
        ("case-backup", ov("F-007", Priority::P4,
            s("Disk links opened by the backup service", "백업 서비스가 연 디스크 링크"),
            s("The backup service opens such links every day. No link went to another place.",
              "백업 서비스가 매일 여는 링크입니다. 다른 곳으로 나간 링크는 없습니다."), &[])),
        ("case-bulk", ov("F-008", Priority::P3,
            s("An analyst read 64 secrets in 12 minutes", "분석 담당자가 12분 동안 비밀 값 64개를 읽음"),
            s("The account may read them, but the reason is not recorded. A confirmation by the owner is advised.",
              "권한이 있는 계정이며 업무 목적은 기록에 없습니다. 담당자에게 확인하기를 권장합니다."), &["A-007"])),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let mut keyed = investigation::rows(&report, &b, &overlays, &source_id)?;
    {
        let mut add = |key: &str, t: Unix, sub: u32, who: u32, op: &str, target: &str, result: &str, ip: &str, src: &str, f: Option<&str>| {
            keyed.push((key.to_string(), Activity {
                id: String::new(), at: t, last: t, count: 1,
                tenant: b.subscriptions[sub as usize - 1].tenant.clone(), subscription: format!("S-{sub:02}"),
                principal: format!("U-{who:02}"), operation: op.into(), target: target.into(), result: result.into(),
                source_ip: ip.into(), source: source_id(src), findings: f.map(Into::into).into_iter().collect(),
            }));
        };
        add("alert", at(11, 18, 8, 20), 1, 1, "FDAI alert: new network for an app", "deploy-bot-example", "raised", "-", "entra_sign_in", Some("F-001"));
        add("disable", at(11, 18, 9, 6), 1, 7, "Update service principal: disable", "deploy-bot-example", "success", "192.0.2.5", "entra_audit", Some("F-001"));
        add("secret-del", at(11, 18, 9, 12), 1, 7, "Remove application credential", "deploy-bot-example", "success", "192.0.2.5", "entra_audit", Some("F-001"));
        add("key1", at(11, 19, 10, 40), 1, 7, "Microsoft.Storage/storageAccounts/regenerateKey/action (key1)", "stexampleorders", "success", "192.0.2.5", "activity_log", Some("F-001"));
        add("sessions", at(11, 24, 11, 5), 3, 7, "Revoke sign-in sessions", "partner07@example.com", "success", "192.0.2.5", "entra_audit", Some("F-005"));
        add("aikey", at(11, 30, 22, 0), 5, 7, "Secret scan: key in a code repository", "ai-example-lab", "found", "-", "code_scan", Some("F-009"));
        add("port", at(12, 1, 8, 1), 6, 7, "Network rule read: port 22 open to the internet", "nsg-example-dev", "open", "-", "resource_inventory", Some("F-010"));
        add("diag", at(12, 1, 8, 2), 4, 7, "Diagnostic setting read", "stexampledata", "off", "-", "resource_inventory", Some("F-011"));
        add("db-closed", at(11, 12, 14, 30), 2, 7, "Microsoft.Sql/servers/write: public access off", "sql-example-shared", "success", "192.0.2.5", "activity_log", Some("F-012"));
        add("db-read", at(12, 1, 8, 3), 2, 7, "Public access read", "sql-example-shared", "off", "-", "resource_inventory", Some("F-012"));
        add("cert", at(11, 14, 11, 0), 1, 7, "Certificate renewed", "cert-example-web", "success", "192.0.2.5", "activity_log", Some("F-013"));
    }
    let regular = [
        ("Microsoft.Compute/virtualMachines/read", "vm-example-batch", 1u32, 6u32, "192.0.2.20"),
        ("Microsoft.Storage/storageAccounts/read", "stexampleorders", 1, 8, "192.0.2.41"),
        ("Microsoft.Web/sites/restart/action", "app-example-web", 1, 7, "192.0.2.5"),
        ("Microsoft.Resources/deployments/write", "deploy-example-shared", 2, 7, "192.0.2.5"),
        ("Microsoft.Insights/metrics/read", "appi-example", 2, 8, "192.0.2.41"),
        ("Microsoft.KeyVault/vaults/read", "kv-example-data", 4, 4, "192.0.2.31"),
        ("Microsoft.CognitiveServices/accounts/read", "ai-example-lab", 5, 4, "192.0.2.31"),
        ("Microsoft.Compute/disks/read", "disk-example-files", 2, 6, "192.0.2.20"),
        ("User sign-in", "portal", 3, 3, "192.0.2.60"),
        ("Microsoft.Network/networkSecurityGroups/read", "nsg-example-dev", 6, 7, "192.0.2.5"),
    ];
    let mut seed = 20_261_101_u64;
    let mut next = |n: u64| {
        // Knuth's MMIX generator: the same rows on every run.
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_763_957_919);
        (seed >> 33) % n
    };
    for _ in 0..rows.saturating_sub(keyed.len()) {
        let (op, target, sub, who, ip) = regular[next(regular.len() as u64) as usize];
        let t = b.meta.period_from + next(30 * 86_400) as i64;
        let result = if next(40) == 0 { "failure" } else { "success" };
        let source = if op == "User sign-in" { "entra_sign_in" } else { "activity_log" };
        keyed.push((String::new(), Activity {
            id: String::new(), at: t, last: t, count: 1,
            tenant: b.subscriptions[sub as usize - 1].tenant.clone(), subscription: format!("S-{sub:02}"),
            principal: format!("U-{who:02}"), operation: op.into(), target: target.into(), result: result.into(),
            source_ip: ip.into(), source: source_id(source), findings: Vec::new(),
        }));
    }
    keyed.sort_by_key(|(_, a)| a.at);
    let mut ids = BTreeMap::new();
    for (i, (key, mut a)) in keyed.into_iter().enumerate() {
        a.id = format!("E-{:05}", i + 1);
        if !key.is_empty() {
            ids.insert(key, a.id.clone());
        }
        b.activities.push(a);
    }
    let e = |keys: &[&str]| -> Vec<String> { keys.iter().filter_map(|k| ids.get(*k).cloned()).collect() };

    let gap = |code: &str| match code {
        "entra_sign_in" => s("Sign-ins of apps are kept for 14 days only. Send them to a workspace to see the whole period.",
            "앱 로그인 기록은 14일치만 있습니다. 작업 영역으로 보내면 전체 기간을 볼 수 있습니다."),
        "storage_access" => s("Access logs are off, so downloads cannot be shown or ruled out. Turn on the diagnostic setting.",
            "접근 기록이 꺼져 있어 파일을 내려받았는지 확인할 수 없습니다. 진단 설정을 켜면 이후 기록을 확인할 수 있습니다."),
        "vault_audit" => s("One vault has logs from November 20 only. Earlier reads cannot be seen.",
            "키 저장소 하나는 11월 20일부터만 기록이 있습니다. 그전에 읽은 기록은 볼 수 없습니다."),
        _ => String::new(),
    };
    let meta: [(String, &str); 8] = [
        (s("Azure activity log", "Azure 활동 로그"), "AzureActivity | where TimeGenerated between (from .. to)"),
        (s("Entra ID sign-ins", "Entra ID 로그인"), "union SigninLogs, AADServicePrincipalSignInLogs"),
        (s("Entra ID audit", "Entra ID 감사"), "AuditLogs | where TimeGenerated between (from .. to)"),
        (s("Storage access", "저장소 접근"), "StorageBlobLogs"),
        (s("Key vault audit", "키 저장소 감사"), "AzureDiagnostics | where ResourceProvider == 'MICROSOFT.KEYVAULT'"),
        (s("Role assignments", "역할 할당"), "authorizationresources | where type =~ 'microsoft.authorization/roleassignments'"),
        (s("Resource settings", "리소스 설정"), "resources | project id, type, properties"),
        (s("Code repository scan", "코드 저장소 검사"), "FDAI secret scan"),
    ];
    for (c, (name, query)) in report.coverage.iter().zip(meta) {
        let id = source_id(&c.source);
        let seen = b.activities.iter().filter(|a| a.source == id).map(|a| u64::from(a.count)).sum();
        b.sources.push(Source {
            id, name, scope: s("6 subscriptions, 3 tenants", "구독 6개, 테넌트 3개"), query: query.into(),
            from: Some(b.meta.period_from), to: Some(b.meta.generated_at), rows: Some(seen),
            coverage: investigation::coverage(&c.state), gap: gap(&c.source),
        });
    }
    let (found, _) = investigation::findings(&report, &b, &overlays, &ids, "Q-06", &sentence);
    b.findings = found;

    // Findings of other checks, which are not part of the investigation format.
    let st = |kind, text: String, evidence: Vec<String>| Statement { kind, text, evidence, author: Author::Rule };
    let mut plain = |id: &str, p, state, title: String, plain: String, t: u32, seen: (Unix, Unix), statements, actions: &[&str]| {
        b.findings.push(Finding {
            id: id.into(), priority: p, verdict: Verdict::Confirmed, state, title, plain, tenant: format!("T-{t:02}"),
            first_seen: seen.0, last_seen: seen.1, statements, actions: actions.iter().map(|a| (*a).to_string()).collect(),
        });
    };
    let now = at(12, 1, 8, 0);
    plain("F-009", Priority::P2, FindingState::Open,
        s("An AI key stands in a code repository", "AI 서비스 키가 코드 저장소에 있음"),
        s("A key of the AI test service is still readable in the code. The change was reported as done, but no record shows it.",
          "AI 실험 서비스의 키를 코드에서 아직 읽을 수 있습니다. 교체 완료로 보고됐으며 교체 기록은 확인되지 않았습니다."), 3, (at(11, 1, 0, 0), at(11, 30, 22, 0)),
        vec![st(StatementKind::Fact, s("The scan of November 30 found the key again.", "11월 30일 검사에서 키가 다시 발견됐습니다."), e(&["aikey"])),
             st(StatementKind::WhyAllowed, s("The service accepts keys next to sign-in with an identity.", "이 서비스는 ID 로그인과 함께 키 사용도 허용합니다."), vec!["Q-07".into()])],
        &["A-008"]);
    plain("F-010", Priority::P3, FindingState::Open,
        s("A management port is open to the internet", "관리 포트가 인터넷에 열려 있음"),
        s("Two development servers accept SSH from every address.", "개발 서버 두 대가 모든 주소에서 SSH 접속을 받습니다."), 1, (at(11, 1, 0, 0), now),
        vec![st(StatementKind::Fact, s("The network rule still allows port 22 from every address.", "네트워크 규칙이 여전히 모든 주소에 22번 포트를 허용합니다."), e(&["port"]))], &["A-009"]);
    plain("F-011", Priority::P4, FindingState::Open,
        s("Access logs of storage are off", "저장소 접근 기록이 꺼져 있음"),
        s("Without these logs, it is not possible to tell who read a file.", "이 기록이 없으면 누가 파일을 읽었는지 알 수 없습니다."), 3, (at(11, 1, 0, 0), now),
        vec![st(StatementKind::Fact, s("The diagnostic setting is off.", "진단 설정이 꺼져 있습니다."), e(&["diag"]))], &["A-010"]);
    plain("F-012", Priority::P2, FindingState::Resolved,
        s("A database accepted connections from the internet", "데이터베이스가 인터넷 접속을 받음"),
        s("Public access was turned off, and a later check found it still off.", "공용 접속을 껐고, 이후 점검에서도 꺼져 있었습니다."), 1, (at(11, 1, 0, 0), at(11, 12, 14, 30)),
        vec![st(StatementKind::Fact, s("Public access is off.", "공용 접속이 꺼져 있습니다."), e(&["db-closed", "db-read"]))], &["A-011"]);
    plain("F-013", Priority::P3, FindingState::Resolved,
        s("A web certificate was about to expire", "웹 인증서 만료가 다가옴"),
        s("The certificate was renewed before it expired.", "만료되기 전에 인증서를 갱신했습니다."), 1, (at(11, 1, 0, 0), at(11, 14, 11, 0)),
        vec![st(StatementKind::Fact, s("The certificate was renewed.", "인증서를 갱신했습니다."), e(&["cert"]))], &["A-012"]);

    // One model sentence that its record supports, to show how it is marked.
    if let Some(f) = b.findings.iter_mut().find(|f| f.id == "F-001") {
        f.statements.push(Statement {
            kind: StatementKind::Inference,
            text: s("The leaked secret probably worked until ops-lead@example.com removed it.",
                "유출된 비밀 값은 ops-lead@example.com이 지울 때까지 쓸 수 있었던 것으로 보입니다."),
            evidence: e(&["secret-del"]),
            author: Author::Ai,
        });
    }
    let find = |keys: &[&str]| e(keys);
    for (id, keys) in [
        ("U-01", &["case-key#0", "disable", "secret-del"][..]), ("U-02", &["case-role#0", "case-role#2"]),
        ("U-03", &["case-signin#0", "case-signin#1", "sessions"]), ("U-04", &["case-bulk#0"]),
        ("U-05", &["case-patch#0"]), ("U-06", &["case-backup#0"]), ("U-07", &["disable", "key1"]),
    ] {
        if let Some(p) = b.principals.iter_mut().find(|p| p.id == id) {
            p.evidence = find(keys);
        }
    }
    b.ai_keys = vec![
        AiKey { id: "K-01".into(), subscription: "S-05".into(), resource: "ai-example-lab".into(),
            found_in: s("Code repository", "코드 저장소"), last_used: Some(at(11, 29, 15, 12)), rotated_at: None,
            verdict: Verdict::Confirmed, note: s("Still valid", "아직 쓸 수 있음"), evidence: e(&["aikey"]) },
        AiKey { id: "K-02".into(), subscription: "S-05".into(), resource: "ai-example-chat".into(),
            found_in: s("Not found outside", "밖에서 발견되지 않음"), last_used: Some(at(11, 30, 18, 40)), rotated_at: Some(at(11, 6, 10, 0)),
            verdict: Verdict::Normal, note: s("Changed in this period", "이번 기간에 바꿈"), evidence: vec!["Q-07".into()] },
        AiKey { id: "K-03".into(), subscription: "S-04".into(), resource: "ai-example-search".into(),
            found_in: s("Not found outside", "밖에서 발견되지 않음"), last_used: None, rotated_at: None,
            verdict: Verdict::Normal, note: s("No key use, identity only", "키를 쓰지 않고 ID로만 접속"), evidence: vec!["Q-07".into()] },
    ];

    let owner = [s("Platform team", "플랫폼팀"), s("Order service team", "주문 서비스팀"), s("Data team", "데이터팀"), s("Partner manager", "협력사 관리 담당")];
    let act = |n: u32, title: String, target: &str, command: &str, impact: String, rollback: String, who: usize, due, check: String, state, checked: Option<Unix>, ev: Vec<String>, result: String| Action {
        id: format!("A-{n:03}"), title, target: target.into(), command: command.into(), impact, rollback,
        owner: owner[who].clone(), due: Some(due), check, state, checked_at: checked, check_evidence: ev, check_result: result,
    };
    let none = || s("To be checked", "확인 예정");
    b.actions = vec![
        act(1, s("Stop the leaked app and delete its secret", "유출된 앱을 멈추고 비밀 값 삭제"), "deploy-bot-example",
            "az ad sp update --id <app> --set accountEnabled=false", s("Deployments with this app stop.", "이 앱을 쓰는 배포가 멈춥니다."),
            s("Enable the app again with a new secret.", "새 비밀 값을 만든 뒤 앱을 다시 켭니다."), 0, at(11, 18, 18, 0),
            s("Audit log shows the app as disabled and the secret as removed.", "감사 기록에 앱 중지와 비밀 값 삭제가 있음"),
            ActionState::Verified, Some(at(11, 18, 9, 12)), e(&["disable", "secret-del"]), s("Both records are there.", "두 기록이 모두 있습니다.")),
        act(2, s("Change the second storage key", "저장소의 두 번째 키 교체"), "stexampleorders",
            "az storage account keys renew -n stexampleorders --key secondary", s("Apps that use the second key lose access until they get the new one.", "두 번째 키를 쓰는 앱은 새 키를 받을 때까지 접속이 끊깁니다."),
            s("The old key cannot come back. Give the new key to the apps.", "이전 키로 돌아갈 수 없습니다. 앱에 새 키를 넣습니다."), 1, at(12, 2, 18, 0),
            s("Activity log shows a change of both keys.", "활동 로그에 두 키의 교체가 모두 있음"),
            ActionState::InProgress, Some(at(11, 19, 10, 40)), e(&["key1"]), s("Only the first key was changed.", "첫 번째 키만 바꿨습니다.")),
        act(3, s("Hide secrets in build logs", "빌드 로그에서 비밀 값 가리기"), "deploy-example-shared", "-",
            s("None for running services.", "실행 중인 서비스에는 영향이 없습니다."), s("Take back the setting.", "설정을 되돌립니다."), 0, at(12, 12, 18, 0),
            s("A test build shows no secret.", "시험 빌드의 로그에 비밀 값이 없음"), ActionState::Open, None, vec![], none()),
        act(4, s("Take back the role of the unknown app", "미확인 앱의 역할 회수"), "sync-helper-example",
            "az role assignment delete --assignee <app> --role Reader --scope <subscription>", s("None known. No owner is registered.", "알려진 영향이 없습니다. 등록된 담당자가 없습니다."),
            s("Give the role again.", "역할을 다시 줍니다."), 0, at(11, 27, 18, 0),
            s("The role is gone from the list of assignments.", "역할 할당 목록에 이 역할이 없음"),
            ActionState::Contradicted, Some(at(12, 1, 8, 0)), e(&["case-role#2"]), s("Reported as done on November 26, but the role is still there.", "11월 26일에 완료로 보고됐으나 기록에 역할이 남아 있습니다.")),
        act(5, s("Close the disk link", "디스크 링크 닫기"), "disk-example-app01",
            "az disk revoke-access -g rg-example -n disk-example-app01", s("None.", "없습니다."), s("Not needed.", "필요 없습니다."), 0, at(11, 18, 18, 0),
            s("The disk has no open link.", "열린 링크가 없음"), ActionState::Verified, Some(at(11, 18, 4, 5)), e(&["case-disk#1"]), s("The link expired.", "링크가 만료됐습니다.")),
        act(6, s("Confirm with the partner and require a second factor", "협력사에 확인하고 두 번째 인증 요구"), "partner07@example.com",
            "-", s("The partner needs to register a second factor.", "협력사 사용자의 두 번째 인증 등록이 필요합니다."), s("Take back the policy.", "정책을 되돌립니다."), 3, at(12, 3, 18, 0),
            s("Sign-ins of this account show a second factor.", "이 계정의 로그인 기록에 두 번째 인증이 있음"),
            ActionState::InProgress, Some(at(11, 24, 11, 5)), e(&["sessions"]), s("Sessions were ended. The policy is not there yet.", "세션은 종료했고 정책은 적용 전입니다.")),
        act(7, s("Confirm the purpose with the analyst", "분석 담당자에게 업무 목적 확인"), "analyst11@example.com", "-", s("None.", "없습니다."), s("Not needed.", "필요 없습니다."), 2, at(12, 5, 18, 0),
            s("The answer is recorded in FDAI.", "답변이 FDAI에 기록됨"), ActionState::Open, None, vec![], none()),
        act(8, s("Change the AI key and remove it from the code", "AI 키를 바꾸고 코드에서 삭제"), "ai-example-lab",
            "az cognitiveservices account keys regenerate -n ai-example-lab -g rg-example --key-name key1", s("Tests with the old key stop.", "이전 키를 쓰는 실험이 멈춥니다."),
            s("The old key cannot come back.", "이전 키로 돌아갈 수 없습니다."), 2, at(11, 20, 18, 0),
            s("Activity log shows the change and the scan finds no key.", "활동 로그에 교체가 있고 검사에서 키가 나오지 않음"),
            ActionState::Claimed, None, vec![], s("Reported as done on November 19. No record of a change was found.", "11월 19일에 완료로 보고됐으며 교체 기록은 확인되지 않았습니다.")),
        act(9, s("Close the management port", "관리 포트 닫기"), "nsg-example-dev",
            "az network nsg rule update --nsg-name nsg-example-dev -n allow-ssh --access Deny", s("Developers need the bastion to connect.", "개발자는 Bastion으로 접속하게 됩니다."),
            s("Set the rule to Allow again.", "규칙을 다시 허용으로 바꿉니다."), 0, at(11, 25, 18, 0),
            s("No rule allows port 22 from every address.", "모든 주소에 22번 포트를 허용하는 규칙이 없음"), ActionState::Open, Some(at(12, 1, 8, 1)), e(&["port"]), s("The port is still open.", "포트가 아직 열려 있습니다.")),
        act(10, s("Turn on access logs of storage", "저장소 접근 기록 켜기"), "stexampledata", "az monitor diagnostic-settings create --resource <storage> --logs <read, write, delete>",
            s("Log storage costs grow.", "로그 보관 비용이 늘어납니다."), s("Turn the setting off.", "설정을 끕니다."), 2, at(12, 15, 18, 0),
            s("Logs arrive in the workspace.", "작업 영역에 기록이 들어옴"), ActionState::Open, None, vec![], none()),
        act(11, s("Turn off public access of the database", "데이터베이스 공용 접속 끄기"), "sql-example-shared", "az sql server update -n sql-example-shared -g rg-example --enable-public-network false",
            s("Connections over the internet stop.", "인터넷을 통한 접속이 끊깁니다."), s("Turn it on again.", "다시 켭니다."), 0, at(11, 14, 18, 0),
            s("Public access reads as off.", "공용 접속이 꺼짐으로 조회됨"), ActionState::Verified, Some(at(12, 1, 8, 3)), e(&["db-closed", "db-read"]), s("It was turned off and is still off.", "껐고, 지금도 꺼져 있습니다.")),
        act(12, s("Renew the web certificate", "웹 인증서 갱신"), "cert-example-web", "-", s("None.", "없습니다."), s("Not needed.", "필요 없습니다."), 1, at(11, 20, 18, 0),
            s("The new end date is later than the old one.", "새 만료일이 이전보다 늦음"), ActionState::Verified, Some(at(11, 14, 11, 0)), e(&["cert"]), s("Renewed.", "갱신됐습니다.")),
    ];

    let step = |t, kind, title: String, detail: String, keys: &[&str]| Step { at: t, kind, title, detail, evidence: e(keys) };
    let node = |id: &str, column, label: &str, detail: String, reach, ev: Vec<String>| ImpactNode { id: id.into(), column, label: label.into(), detail, reach, evidence: ev };
    let edge = |from: &str, to: &str, label: String| ImpactEdge { from: from.into(), to: to.into(), label };
    let q = |question: String, fact: String, judgement: String, limit: String, keys: &[&str]| Question { question, fact, judgement, limit, evidence: e(keys) };
    b.incidents = vec![Incident {
        id: "I-01".into(),
        finding: "F-001".into(),
        title: s("Use of the leaked deployment app", "유출된 배포 앱의 사용"),
        questions: vec![
            q(s("How it started", "시작 경위"), s("The app signed in from an address that it had never used.", "앱이 이전에 사용한 적 없는 주소에서 로그인했습니다."),
              s("The secret came from an open build log.", "공개된 빌드 로그에서 비밀 값을 얻은 것으로 봅니다."), s("Who opened the build log is not recorded.", "빌드 로그를 누가 열었는지는 기록이 없습니다."), &["case-key#0"]),
            q(s("Scope of impact", "영향 범위"), s("Storage keys, one server disk and the roles of the subscription.", "저장소 키, 서버 디스크 하나, 구독의 역할입니다."),
              s("The key vault stayed closed.", "키 저장소는 열리지 않았습니다."), s("Resources that the keys open are not visible without storage logs.", "저장소 기록이 없어 키로 무엇을 열었는지 볼 수 없습니다."), &["case-key#1", "case-disk#0", "case-role#1", "case-refused#0"]),
            q(s("Data leaving the environment", "자료 유출 여부"), s("A disk link was open for one hour.", "디스크 링크가 한 시간 열려 있었습니다."),
              s("The records do not settle it.", "유출 여부를 확정하기 어렵습니다."), s("Access logs of storage are off.", "저장소 접근 기록이 꺼져 있습니다."), &["case-disk#0"]),
            q(s("Current state", "현재 상태"), s("The app is disabled. The role of the second app is still there.", "앱은 멈췄습니다. 두 번째 앱의 역할은 남아 있습니다."),
              s("Follow-up is advised. One access path remains.", "추가 조치를 권장합니다. 접근 경로가 하나 남아 있습니다."), s("Sign-ins of the second app are visible for 14 days only.", "두 번째 앱의 로그인은 14일치만 볼 수 있습니다."), &["disable", "case-role#2"]),
        ],
        steps: vec![
            step(at(11, 18, 2, 14), StepKind::Attack, s("Sign-in with the leaked secret", "유출된 비밀 값으로 로그인"), s("First use of this address by the app", "앱이 이 주소를 처음 사용"), &["case-key#0"]),
            step(at(11, 18, 2, 22), StepKind::Attack, s("Storage keys read", "저장소 키를 읽음"), s("Twice within nine minutes", "9분 동안 두 번"), &["case-key#1"]),
            step(at(11, 18, 2, 39), StepKind::Attack, s("New app created", "새 앱을 만듦"), s("sync-helper-example", "sync-helper-example"), &["case-role#0"]),
            step(at(11, 18, 2, 47), StepKind::Attack, s("Role given to the new app", "새 앱에 역할을 줌"), s("Reader on the subscription", "구독 전체 읽기 역할"), &["case-role#1"]),
            step(at(11, 18, 2, 52), StepKind::Attack, s("Key vault tried, refused", "키 저장소 접근 시도, 차단됨"), s("14 requests refused", "요청 14번 모두 거부"), &["case-refused#0"]),
            step(at(11, 18, 3, 5), StepKind::Attack, s("Disk link opened", "디스크 링크를 엶"), s("For one hour", "한 시간 동안"), &["case-disk#0"]),
            step(at(11, 18, 8, 20), StepKind::Detection, s("FDAI alert", "FDAI 알림"), s("New address for an app", "앱의 새 주소"), &["alert"]),
            step(at(11, 18, 9, 6), StepKind::Response, s("App disabled", "앱을 멈춤"), s("Secret deleted six minutes later", "6분 뒤 비밀 값 삭제"), &["disable", "secret-del"]),
            step(at(11, 19, 10, 40), StepKind::Response, s("First storage key changed", "저장소 첫 번째 키 교체"), s("The second key is still the old one", "두 번째 키는 교체 전"), &["key1"]),
        ],
        nodes: vec![
            node("n1", 0, "203.0.113.24", s("Unknown address", "미확인 주소"), Reach::Used, e(&["case-key#0"])),
            node("n2", 1, "deploy-bot-example", s("Leaked app", "유출된 앱"), Reach::Used, e(&["case-key#0"])),
            node("n3", 2, "stexampleorders", s("Storage, keys read", "저장소, 키를 읽음"), Reach::Used, e(&["case-key#1"])),
            node("n4", 2, "disk-example-app01", s("Disk, link for one hour", "디스크, 링크 한 시간"), Reach::Used, e(&["case-disk#0"])),
            node("n5", 2, "sync-helper-example", s("New app with a role", "역할을 받은 새 앱"), Reach::Used, e(&["case-role#1"])),
            node("n6", 2, "kv-example-prod", s("Key vault, refused", "키 저장소, 거부됨"), Reach::Blocked, e(&["case-refused#0"])),
            node("n7", 3, &s("Order files", "주문 파일"), s("No access logs", "접근 기록 없음"), Reach::Unknown, vec!["Q-04".into()]),
            node("n8", 3, "sub-example-prod", s("214 resources can be read", "리소스 214개를 읽을 수 있음"), Reach::Reachable, vec!["S-01".into(), "Q-06".into()]),
        ],
        edges: vec![
            edge("n1", "n2", s("sign-in", "로그인")), edge("n2", "n3", s("read keys", "키 읽기")), edge("n2", "n4", s("open link", "링크 열기")),
            edge("n2", "n5", s("give role", "역할 부여")), edge("n2", "n6", s("refused", "거부")), edge("n3", "n7", s("possible", "가능")), edge("n5", "n8", s("may read", "읽기 가능")),
        ],
    }];

    let term = |a: String, m: String| Term { term: a, meaning: m };
    b.glossary = vec![
        term(s("App secret", "앱 비밀 값"), s("A password that a program uses to sign in.", "프로그램이 로그인할 때 쓰는 비밀번호입니다.")),
        term(s("Role", "역할"), s("What an account may do, and where.", "계정이 어디에서 무엇을 할 수 있는지 정한 권한입니다.")),
        term(s("Subscription", "구독"), s("A unit in Azure that holds resources and their cost.", "Azure에서 리소스와 비용을 묶는 단위입니다.")),
        term(s("Tenant", "테넌트"), s("The directory of an organization with its accounts.", "조직의 계정을 모아 둔 디렉터리입니다.")),
        term(s("Key vault", "키 저장소"), s("A service that keeps passwords, keys and certificates.", "비밀번호, 키, 인증서를 보관하는 서비스입니다.")),
        term(s("Second factor", "두 번째 인증"), s("A check on a phone or a key next to the password.", "비밀번호에 더해 휴대폰이나 보안 키로 확인하는 절차입니다.")),
    ];
    let h = |label: &str, v: [u32; 4]| HistoryPoint { label: label.into(), p1: v[0], p2: v[1], p3: v[2], p4: v[3] };
    b.history = vec![
        h("2026-06", [1, 4, 3, 2]), h("2026-07", [0, 5, 3, 2]), h("2026-08", [0, 4, 4, 2]),
        h("2026-09", [0, 4, 3, 1]), h("2026-10", [0, 3, 2, 1]), h("2026-11", [2, 3, 2, 1]),
    ];
    let pf = |id: &str, priority, verdict| PreviousFinding {
        id: id.into(), title: b.finding(id).map(|f| f.title.clone()).unwrap_or_default(), priority, verdict, state: FindingState::Open,
    };
    b.previous = Some(Previous {
        report_id: "RPT-2026-10".into(),
        period_label: "2026-10".into(),
        findings: vec![
            pf("F-005", Priority::P4, Verdict::Normal), pf("F-006", Priority::P2, Verdict::Suspected),
            pf("F-009", Priority::P2, Verdict::Confirmed), pf("F-010", Priority::P3, Verdict::Confirmed),
            pf("F-011", Priority::P4, Verdict::Confirmed), pf("F-012", Priority::P2, Verdict::Confirmed),
            pf("F-013", Priority::P3, Verdict::Confirmed),
        ],
    });
    Ok(b)
}
