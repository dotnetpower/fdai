// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells the alert channels that a real change waits for a person, and once more shortly before the
//! request ends without an answer. A practice question changes nothing, so nobody is told about it.

use super::finding_delivery::enqueue_notice;
use super::incident_shares::{cell, in_path, rows};
use super::{current_unix_secs, graph_mail::recent_mail_settings, AlertSeverity, OperationalAlertEvent};
use fdai_adapter_cloud::alert_mail::MailLang;
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};

pub(super) const SOURCE: &str = "approval_request";
const WAITS: &str = "approval_waits";
const ENDS: &str = "approval_ends_soon";
/// The ID of the request follows, so that the message links to it.
const REQUEST: &str = "approval:";
/// Requests handled in one round.
const BATCH: usize = 5;

/// The changes that FDAI makes, in words.
const CHANGES: &[(&str, &str, &str)] = &[
    ("remediate.tag-add", "태그 추가", "Add a tag"),
    ("remediate.set-tls-policy", "보안 연결 설정 변경", "Change the secure connection settings"),
    ("remediate.disable-public-access", "공개 접근 끄기", "Turn off public access"),
    ("remediate.enable-rbac", "역할 기반 접근 켜기", "Turn on role-based access"),
    ("remediate.enable-backup-protection", "백업 보호 켜기", "Turn on backup protection"),
    ("remediate.restrict-network-access", "네트워크 접근 제한", "Restrict network access"),
    ("remediate.enable-encryption", "암호화 켜기", "Turn on encryption"),
    ("remediate.enable-tde", "데이터베이스 암호화 켜기", "Turn on database encryption"),
    ("remediate.assign-identity", "관리 ID 지정", "Assign a managed identity"),
    ("ops.start-vm", "가상 머신 시작", "Start a virtual machine"),
    ("ops.deallocate-vm", "가상 머신 중지", "Stop a virtual machine"),
    ("ops.scale-out", "인스턴스 늘리기", "Add an instance"),
    ("ops.scale-in", "인스턴스 줄이기", "Remove an instance"),
    ("ops.failover-primary", "예비 서버로 전환", "Switch to the standby server"),
    ("ops.restart-service", "서비스 다시 시작", "Restart a service"),
    ("tool.run-chaos-experiment", "장애 대응 연습", "Run a failure drill"),
    ("tool.run-python-on-vm", "Python 작업 실행", "Run a Python task"),
];

fn change_in_words(action: &str, lang: MailLang) -> &str {
    CHANGES.iter().find(|(known, ..)| *known == action).map_or(action, |(_, ko, en)| match lang {
        MailLang::Ko => ko,
        MailLang::En => en,
    })
}

/// The Console page of the request that a message is about.
pub(super) fn link_path(event: &OperationalAlertEvent) -> Option<String> {
    let id = event.evidence_digest.strip_prefix(REQUEST).filter(|_| event.source == SOURCE)?;
    Some(format!("/operations/hil-queue?item={}", in_path(id)))
}

/// Tells about each open request at most twice. The request of an operator counts once its checks are done. The first message goes out only while the request is
/// new, so an update of FDAI sends nothing about old ones. The second one follows when a quarter of the
/// time is left.
pub(super) async fn tick(client: &mut PgWireClient) -> Result<(), &'static str> {
    let now = current_unix_secs();
    let sql = format!(
        "SELECT id, told, action, resource, severity, ends - {now} FROM ( \
           SELECT substr(r.key, 10) AS id, CASE WHEN r.value ? 'told' THEN '{ENDS}' ELSE '{WAITS}' END AS told, \
             COALESCE(r.value->>'action_type', '') AS action, \
             COALESCE(r.value->'action'->>'target_resource_ref', '') AS resource, \
             COALESCE(r.value->>'severity', 'medium') AS severity, r.updated_at, \
             (r.value->'told'->>'{WAITS}')::bigint AS first, r.value->'told' ? '{ENDS}' AS done, \
             CASE WHEN r.value->'approval_context'->>'expires_at' ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\dZ$' \
               THEN extract(epoch FROM (r.value->'approval_context'->>'expires_at')::timestamptz)::bigint END AS ends \
           FROM state_kv r WHERE r.key LIKE 'hil\\_park:%' AND r.value->>'status' = 'pending' \
             AND r.value->'action'->>'mode' = 'enforce' AND (r.value->'approval_context'->>'origin' = 'agent' OR r.value->>'checks' = 'ready') \
             AND NOT EXISTS (SELECT 1 FROM state_kv d \
               WHERE d.key = 'console_v1:operations:hil_decision:' || substr(r.key, 10))) open \
         WHERE ends > {now} AND CASE told WHEN '{WAITS}' THEN updated_at > now() - interval '1 hour' \
           ELSE NOT done AND (ends - {now}) * 4 <= ends - first END \
         ORDER BY ends LIMIT {BATCH}"
    );
    for request in rows(client, &sql).await? {
        rows(client, "BEGIN").await?;
        let sent = send(client, &request, now).await;
        rows(client, if sent.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
        sent?;
    }
    Ok(())
}

/// Queues one message for each channel. Two Cores send it once, because only one can note it first.
async fn send(client: &mut PgWireClient, request: &[Option<String>], now: u64) -> Result<(), &'static str> {
    let (id, told) = (cell(request, 0), cell(request, 1));
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the key is quoted, and the rest are constants and a number of this program
    let first = format!(
        "UPDATE state_kv SET value = jsonb_set(value, '{{told}}', \
           COALESCE(value->'told', '{{}}') || jsonb_build_object('{told}', {now})) \
         WHERE key = {} AND NOT COALESCE(value->'told', '{{}}') ? '{told}' RETURNING '1'",
        pg_quote_literal(&format!("hil_park:{id}")),
    );
    if rows(client, &first).await?.is_empty() {
        return Ok(());
    }
    let lang = recent_mail_settings().await.lang;
    let change = change_in_words(cell(request, 2), lang);
    let left = time_left(cell(request, 5).parse().unwrap_or(0), lang);
    let (title, summary) = match (lang, told == ENDS) {
        (MailLang::Ko, false) => (
            format!("승인을 기다리는 변경: {change}"),
            format!("{left} 안에 승인하지 않으면 FDAI는 아무것도 바꾸지 않습니다."),
        ),
        (MailLang::Ko, true) => (
            format!("곧 끝나는 승인 요청: {change}"),
            format!("아직 아무도 결정하지 않았습니다. {left} 뒤에 아무것도 바꾸지 않고 요청이 끝납니다."),
        ),
        (MailLang::En, false) => (
            format!("A change waits for approval: {change}"),
            format!("FDAI changes nothing unless somebody approves within {left}."),
        ),
        (MailLang::En, true) => (
            format!("An approval request ends soon: {change}"),
            format!("Nobody has decided yet. The request ends in {left}, and FDAI changes nothing."),
        ),
    };
    let resource = cell(request, 3);
    let event = OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: told.into(),
        severity: AlertSeverity::parse_lossy(cell(request, 4)),
        subscription_id: resource.split('/').next().unwrap_or_default().to_string(),
        resource_id: resource.to_string(),
        title,
        summary,
        recommended_guard: None,
        evidence_digest: format!("{REQUEST}{id}"),
        observed_at: format_utc_rfc3339_now(),
    };
    let digest = fdai_contracts::digest::sha256_prefixed_hex(format!("{told}:{id}").as_bytes());
    let notice = format!("approval-{}", &digest.trim_start_matches("sha256:")[..16]);
    enqueue_notice(client, &notice, &event).await.map(|_| ())
}

/// Whole hours, or minutes for less than two hours. A shorter time than the real one is safe.
fn time_left(seconds: u64, lang: MailLang) -> String {
    let (hours, minutes) = (seconds / 3600, (seconds / 60).max(1));
    match (lang, hours >= 2) {
        (MailLang::Ko, true) => format!("{hours}시간"),
        (MailLang::Ko, false) => format!("{minutes}분"),
        (MailLang::En, true) => format!("{hours} hours"),
        (MailLang::En, false) if minutes == 1 => String::from("1 minute"),
        (MailLang::En, false) => format!("{minutes} minutes"),
    }
}

#[cfg(test)]
#[path = "approval_notices_tests.rs"]
mod tests;
