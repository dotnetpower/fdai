// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an act of a person is called on the screen, and the area it belongs to.

use fdai_contracts::runtime_settings::catalog;

/// The areas in the order of the filter.
pub(crate) const AREAS: [&str; 9] =
    ["alerts", "approvals", "changes", "rules", "settings", "access", "security", "knowledge", "agents"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Label {
    pub area: &'static str,
    pub ko: String,
    pub en: String,
}

impl Label {
    /// `q` is in lower case.
    pub fn has(&self, q: &str) -> bool {
        self.ko.to_lowercase().contains(q) || self.en.to_lowercase().contains(q)
    }
}

pub(super) fn label_of(kind: &str, choice: &str, topic: &str) -> Label {
    let plain = |area, ko: &str, en: &str| Label { area, ko: ko.to_string(), en: en.to_string() };
    let on = choice != "off";
    if let Some(label) = fixed(kind) {
        let (area, ko, en) = label;
        return plain(area, ko, en);
    }
    match kind {
        "operations.hil.decision" if choice.starts_with("approve") => plain("approvals", "조치 승인", "Approved an action"),
        "operations.hil.decision" => plain("approvals", "조치 거절", "Rejected an action"),
        "settings.iam.decision" if choice.starts_with("approve") => plain("access", "콘솔 권한 요청 승인", "Approved a request for Console access"),
        "settings.iam.decision" => plain("access", "콘솔 권한 요청 거절", "Rejected a request for Console access"),
        "governance.rule_switched" if on => plain("rules", "규칙 켜기", "Turned a rule on"),
        "governance.rule_switched" => plain("rules", "규칙 끄기", "Turned a rule off"),
        "governance.normal_work_changed" if on => plain("alerts", "정상 작업으로 등록", "Registered as normal work"),
        "governance.normal_work_changed" => plain("alerts", "정상 작업 등록 해제", "No longer registered as normal work"),
        "governance.monitoring_setting_changed" => {
            let (ko, en) = monitoring(topic);
            if topic == "none" {
                plain("settings", ko, en)
            } else if on {
                plain("settings", &format!("감시 기준 저장: {ko}"), &format!("Saved a monitoring setting: {en}"))
            } else {
                plain("settings", &format!("감시 기준에서 제거: {ko}"), &format!("Removed a monitoring setting: {en}"))
            }
        }
        "governance.azure_setting_changed" => azure(topic, choice),
        "settings.environment.set" | "settings.environment.reset" => {
            let known = catalog().get(topic);
            let (ko, en) = known.map_or((topic, topic), |spec| (spec.label_ko.as_str(), spec.label_en.as_str()));
            if kind.ends_with(".set") {
                plain("settings", &format!("설정 변경: {ko}"), &format!("Changed a setting: {en}"))
            } else {
                plain("settings", &format!("설정을 기본값으로: {ko}"), &format!("Reset a setting: {en}"))
            }
        }
        _ if kind.starts_with("settings.logs.") => {
            let mut parts = kind.split('.').skip(2);
            azure(parts.next().unwrap_or_default(), parts.next().unwrap_or_default())
        }
        _ => family(kind),
    }
}

#[rustfmt::skip]
fn fixed(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match kind {
        "operations.alert.acknowledge" => ("alerts", "알림 확인", "Checked an alert"),
        "operations.alert.reopen" => ("alerts", "알림 다시 열기", "Opened an alert again"),
        "operations.alert.resolve" => ("alerts", "알림 닫기", "Closed an alert"),
        "operations.alert.promoted" => ("alerts", "알림을 인시던트로 올림", "Made an incident of an alert"),
        "operations.alert.close_deleted_resource" => ("alerts", "삭제된 리소스의 알림 닫기", "Closed an alert of a deleted resource"),
        "alert.mute" => ("alerts", "알림 끄기", "Muted alerts"),
        "alert.unmute" => ("alerts", "알림 다시 켜기", "Ended a mute"),
        "alert.suggestion" => ("alerts", "알림 끄기 제안 숨기기", "Hid a suggested mute"),
        "alert.on_call.save" => ("alerts", "당번표 변경", "Changed the on-call schedule"),
        "alert.on_call.end" => ("alerts", "당번표 없앰", "Removed the on-call schedule"),
        "alert.other_installation.confirm" => ("alerts", "우리가 한 FDAI 설치로 확인", "Confirmed another installation of FDAI"),
        "alert.other_installation.end" => ("alerts", "다른 FDAI 설치 확인 취소", "Took back the confirmation of an installation"),
        "operations.incident.create" => ("alerts", "인시던트 만들기", "Created an incident"),
        "operations.incident.intervention" => ("alerts", "인시던트에서 조치 요청", "Asked for an action on an incident"),
        "change.choose_alerts" => ("alerts", "변경 알림 범위 선택", "Chose which changes are told"),

        "hil.approved" => ("approvals", "조치 승인", "Approved an action"),
        "hil.rejected" => ("approvals", "조치 거절", "Rejected an action"),
        "hil.aks_observer.submit" => ("approvals", "AKS 관측기 설치 승인 요청", "Asked to install the AKS observer"),
        "hil.aks_observer.owner_immediate_approve" => ("approvals", "AKS 관측기 설치 승인", "Approved the AKS observer"),

        "change.register" => ("changes", "변경 요청 또는 일정 등록", "Registered a change or a period"),
        "change.approve" => ("changes", "변경 요청 승인", "Approved a change request"),
        "change.reject" => ("changes", "변경 요청 거절", "Rejected a change request"),
        "change.withdraw" => ("changes", "변경 요청 취소", "Withdrew a change request"),
        "change.start" => ("changes", "변경 작업 시작", "Started a change"),
        "change.finish" => ("changes", "변경 작업 완료", "Finished a change"),
        "change.confirm" => ("changes", "변경 결과 확인", "Confirmed the result of a change"),
        "change.undo" => ("changes", "변경 되돌리기", "Undid a change"),
        "change.switch_off" => ("changes", "일정 끝내기", "Ended a period"),
        "change_history.start" => ("changes", "지난 변경 이력 채우기 요청", "Asked to fill in past changes"),
        "change_history.stop" => ("changes", "지난 변경 이력 채우기 중지", "Stopped filling in past changes"),
        "change_history.check" => ("changes", "빠진 변경이 있는지 확인 요청", "Asked to check for missing changes"),

        "governance.exemption.created" => ("rules", "규칙 예외 추가", "Added an exemption"),
        "governance.exemption.revoked" => ("rules", "규칙 예외 취소", "Revoked an exemption"),
        "governance.rule.verify.requested" => ("rules", "규칙 다시 검사 요청", "Asked to check a rule again"),
        "governance.rule_candidate.registered" => ("rules", "규칙 후보 등록", "Registered a rule candidate"),
        "governance.rule_candidate.promoted" => ("rules", "규칙 후보 적용", "Put a rule candidate to use"),
        "governance.workflow.draft.save" => ("rules", "자동화 초안 저장", "Saved an automation draft"),
        "governance.workflow.draft.delete" => ("rules", "자동화 초안 삭제", "Deleted an automation draft"),
        "governance.assessment.interview.save" => ("rules", "점검 질문 답변 저장", "Saved assessment answers"),
        "labs.agent_gateway.config" => ("agents", "에이전트 연결 시험 설정 변경", "Changed the lab for outside agents"),
        "operations.gpu_driver.observe" => ("security", "GPU 드라이버 점검 결과 넣기", "Added a check of GPU drivers"),
        "advisor.config.update" => ("rules", "권장 사항 평가 설정 변경", "Changed how recommendations are rated"),

        "governance.changes_stopped" => ("agents", "모든 자동 변경 멈춤", "Stopped all automatic changes"),
        "governance.changes_allowed" => ("agents", "자동 변경 다시 허용", "Allowed automatic changes again"),
        "governance.action_mode_enforce" => ("agents", "조치를 실제 적용으로 전환", "Let an action change resources"),
        "governance.action_mode_override" => ("agents", "조치를 조건이 차기 전에 실제 적용으로 전환", "Let an action change resources before its conditions were met"),
        "governance.action_mode_shadow" => ("agents", "조치를 관찰 전용으로 전환", "Set an action to observe only"),
        "governance.draft_used" => ("agents", "규칙 초안 사용", "Used a drafted rule"),
        "governance.draft_discarded" => ("agents", "규칙 초안 버리기", "Discarded a drafted rule"),
        "governance.rule_withdrawn" => ("agents", "배운 규칙 거두기", "Withdrew a learned rule"),
        "governance.budget_set" => ("agents", "비용 예산 정하기", "Set a budget"),
        "governance.budget_removed" => ("agents", "비용 예산 없애기", "Removed a budget"),
        "governance.objective_set" => ("agents", "서비스 목표 정하기", "Set an objective"),
        "governance.objective_removed" => ("agents", "서비스 목표 없애기", "Removed an objective"),
        "governance.python_task_stored" => ("agents", "Python 작업 저장", "Stored a Python task"),
        "governance.python_schedule_set" => ("agents", "Python 작업 예약", "Scheduled a Python task"),
        "governance.python_schedule_stopped" => ("agents", "Python 작업 예약 중지", "Stopped a Python schedule"),
        "agents.events_redriven" => ("agents", "실패한 작업 다시 처리", "Processed failed events again"),
        "agents.handover.steward_assign" => ("agents", "에이전트 담당자 지정", "Assigned the owner of an agent"),
        "agents.deliberation.policy.update" => ("agents", "에이전트 논의 설정 변경", "Changed how agents deliberate"),
        "agents.deliberation.feedback" => ("agents", "에이전트 논의 결과 평가", "Rated a deliberation"),

        "settings.iam.user_assign" => ("access", "콘솔 권한 부여", "Granted Console access"),
        "settings.iam.user_revoke" => ("access", "콘솔 권한 회수", "Revoked Console access"),
        "settings.iam.assignment_upsert" => ("access", "콘솔 역할 배정", "Assigned a Console role"),
        "settings.iam.assignment_revoke" => ("access", "콘솔 역할 배정 회수", "Revoked a Console role"),
        "settings.iam.request_create" | "iam.access_request.self_submit" => ("access", "콘솔 권한 요청", "Asked for Console access"),
        "settings.iam.azure_groups.draft" => ("access", "콘솔 권한 그룹 연결 저장", "Saved the groups with Console access"),
        "settings.iam.vm_forensic_danger_zone.draft" => ("access", "VM 조사 권한 초안 저장", "Saved a draft of rights to examine VMs"),

        "settings.general.patch" => ("settings", "일반 설정 변경", "Changed general settings"),
        "settings.runtime.patch" => ("settings", "운영 정책 변경", "Changed the runtime policy"),
        "settings.models.patch" => ("settings", "AI 모델 선택 변경", "Changed the choice of AI models"),
        "settings.models.validate_t2_draft" => ("settings", "심층 분석 모델 확인", "Checked the models for deep analysis"),
        "settings.models.deployment_create" => ("settings", "AI 모델 연결", "Connected an AI model"),
        "settings.models.deployment_delete" => ("settings", "AI 모델 연결 해제", "Disconnected an AI model"),
        "settings.models.provision_requested" => ("settings", "AI 모델 배포 요청", "Asked to deploy AI models"),
        "settings.models.provision_cancelled" => ("settings", "AI 모델 배포 취소", "Cancelled a deployment of AI models"),
        "settings.memory.create" => ("settings", "AI 메모 추가", "Added a note for the AI"),
        "settings.memory.extend" => ("settings", "AI 메모 기간 연장", "Kept a note for the AI longer"),
        "settings.memory.delete" => ("settings", "AI 메모 삭제", "Deleted a note for the AI"),
        "settings.diagnostics.alias_key" => ("settings", "진단 파일에서 이름을 가릴 키 만들기", "Made the key that hides names in diagnostic files"),
        "settings.backup.record" => ("settings", "백업 또는 복원 훈련 기록", "Recorded a backup or a restore drill"),
        "settings.diagnostics.download" => ("settings", "진단 파일 내려받기", "Downloaded a diagnostic file"),
        "settings.onboarding.azure_scope_put" => ("settings", "관리할 Azure 구독 저장", "Saved the managed Azure subscriptions"),
        "settings.onboarding.azure_scope_disconnect" => ("settings", "Azure 구독 연결 해제", "Disconnected the Azure subscriptions"),
        "settings.integrations.patch" => ("settings", "외부 연동 설정 변경", "Changed the integrations"),
        "settings.integrations.test" => ("settings", "외부 연동 연결 시험", "Tested an integration"),
        "settings.integrations.webhooks.upsert" => ("settings", "알림 채널 주소 저장", "Saved the address of a channel"),
        "settings.integrations.webhooks.delete" => ("settings", "알림 채널 주소 삭제", "Deleted the address of a channel"),
        "settings.integrations.console_address" => ("settings", "콘솔 주소 저장", "Saved the address of the Console"),
        "settings.integrations.slack_oauth.patch" => ("settings", "Slack 앱 설정 저장", "Saved the Slack app"),
        "governance.system-map.groups" => ("settings", "시스템 지도 묶음 저장", "Saved the groups of the system map"),
        "evidence.report_schedule.create" => ("settings", "정기 보고서 만들기", "Created a scheduled report"),
        "evidence.report_schedule.patch" => ("settings", "정기 보고서 변경", "Changed a scheduled report"),
        "evidence.report_schedule.delete" => ("settings", "정기 보고서 삭제", "Deleted a scheduled report"),
        "evidence.report_schedule.run_now" | "evidence.report_schedule.run" => ("settings", "정기 보고서 바로 보내기", "Sent a scheduled report now"),
        "evidence.acs_email.activate" => ("settings", "메일 발송 켜기", "Turned mail on"),
        "chat_outside_write_posted" => ("knowledge", "외부 서비스에 올림", "Posted to another service"),
        "chat_outside_write_failed" => ("knowledge", "외부 서비스에 올리지 못함", "Could not post to another service"),
        "chat_live_report_delete" => ("knowledge", "저장한 보고서 삭제", "Deleted a saved report"),
        "chat_answer_sent" => ("knowledge", "채팅 답변 보냄", "Sent an answer of the chat"),
        "chat_live_report_save" => ("knowledge", "보고서로 저장", "Saved an answer as a report"),
        "chat_team_procedure" => ("knowledge", "팀 절차 변경", "Changed a team procedure"),
        "chat_saved_query" => ("knowledge", "저장한 쿼리 변경", "Changed a saved query"),
        "chat_regular_check" => ("knowledge", "정기 점검 변경", "Changed a regular check"),
        "evidence.operations_report.keep" => ("settings", "운영 보고서 보관", "Kept an operations report"),
        "evidence.operations_report.step" => ("settings", "운영 보고서 할 일 표시", "Marked a step of an operations report"),

        "code_security.decision" => ("security", "취약점 처리 결정", "Decided on a finding"),
        "code_security.fix_prepared" => ("security", "취약점 수정안 만들기", "Prepared a fix"),
        "code_security.scan" => ("security", "코드 보안 검사 실행", "Started a code scan"),
        "code_security.repository.save" => ("security", "검사할 코드 저장소 등록", "Registered a repository to scan"),
        "vulnerability_data.refresh" => ("security", "취약점 목록 새로 받기", "Refreshed the vulnerability list"),
        "aks_observer.plan.configure" => ("security", "AKS 관측기 설치 계획 저장", "Planned the AKS observer"),
        "aks_observer.cancel" => ("security", "AKS 관측기 설치 취소", "Cancelled the AKS observer"),
        "aks_observer.enroll" => ("security", "AKS 관측기 등록", "Enrolled an AKS observer"),
        "aks_observer.revoke" => ("security", "AKS 관측기 등록 해제", "Revoked an AKS observer"),

        "governance.repositories.connect" => ("knowledge", "문서 저장소 연결", "Connected a repository"),
        "governance.repositories.read" => ("knowledge", "문서 저장소 다시 읽기", "Read a repository again"),
        "governance.repositories.allow_code" => ("knowledge", "저장소의 코드 읽기 켬", "Let the chat read the code of a repository"),
        "governance.repositories.end_code" => ("knowledge", "저장소의 코드 읽기 끔", "Stopped reading the code of a repository"),
        "governance.repositories.allow_issues" => ("knowledge", "저장소에 이슈 올리기 켬", "Let people post issues to a repository"),
        "governance.repositories.end_issues" => ("knowledge", "저장소에 이슈 올리기 끔", "Stopped posting issues to a repository"),
        "governance.repositories.disconnect" => ("knowledge", "문서 저장소 연결 해제", "Disconnected a repository"),
        "governance.documents.save" | "governance.documents.commit_upload" => ("knowledge", "운영 문서 저장", "Saved an operating document"),
        "governance.documents.activate" => ("knowledge", "운영 문서 사용", "Put an operating document to use"),
        "governance.documents.deactivate" => ("knowledge", "운영 문서 사용 중지", "Stopped using an operating document"),
        "governance.documents.delete" => ("knowledge", "운영 문서 삭제", "Deleted an operating document"),
        "governance.documents.revert" => ("knowledge", "운영 문서를 이전 내용으로", "Went back to an earlier document"),
        "governance.documents.distill" => ("knowledge", "운영 문서에서 지식 추출", "Read knowledge from a document"),
        "governance.documents.reconcile" => ("knowledge", "운영 문서 다시 맞추기", "Reconciled the operating documents"),
        "knowledge.ingest" => ("knowledge", "지식 추가", "Added knowledge"),
        _ => return None,
    })
}

/// The names of a family of acts. A kind without a name of its own is still shown, under its own words.
fn family(kind: &str) -> Label {
    if let Some(label) = message_channel(kind) {
        return label;
    }
    let words = kind.replace(['.', '_', '-'], " ");
    #[rustfmt::skip]
    let (area, ko, en) = match kind {
        _ if kind.starts_with("operations.alert.") => ("alerts", "알림 확인 (사유 기록)", "Checked an alert with a reason"),
        _ if kind.starts_with("advisor.disposition.") => ("rules", "권장 사항 처리", "Decided on a recommendation"),
        _ if kind.starts_with("hil.") => ("approvals", "승인 관련 작업", "Approval"),
        _ if kind.starts_with("settings.mcp_connection.") => ("settings", "외부 도구 연결 변경", "Changed the connection to an outside tool"),
        _ if kind.starts_with("settings.integrations.") && kind.contains("test") => ("settings", "알림 채널로 시험 메시지 보내기", "Sent a test message"),
        _ if kind.starts_with("settings.integrations.a1_channel.") => ("settings", "대화 채널 설정 변경", "Changed a chat channel"),
        _ if kind.starts_with("settings.integrations.") => ("settings", "외부 연동 설정 변경", "Changed an integration"),
        _ if kind.starts_with("settings.iam.") || kind.starts_with("iam.") => ("access", "콘솔 권한 변경", "Changed Console access"),
        _ if kind.starts_with("settings.") => ("settings", "설정 변경", "Changed a setting"),
        _ if kind.starts_with("change") => ("changes", "변경 관리 작업", "Change management"),
        _ if kind.starts_with("agents.") => ("agents", "에이전트 관련 작업", "Agent"),
        _ if kind.starts_with("governance.documents.") => ("knowledge", "운영 문서 작업", "Operating document"),
        _ if kind.starts_with("governance.") => ("rules", "규칙 관련 작업", "Rule"),
        _ if kind.contains("security") => ("security", "보안 작업", "Security"),
        _ => ("settings", "기타 작업", "Other"),
    };
    Label { area, ko: format!("{ko} ({words})"), en: format!("{en} ({words})") }
}

/// The settings of the apps that FDAI sends messages to, with the name of the app.
fn message_channel(kind: &str) -> Option<Label> {
    let rest = kind.strip_prefix("settings.integrations.")?;
    let named = |ko: String, en: String| Some(Label { area: "settings", ko, en });
    match rest {
        "channel.upsert" | "channel.patch" => return named("알림 채널 저장".into(), "Saved a channel for alerts".into()),
        "channel.delete" => return named("알림 채널 삭제".into(), "Deleted a channel for alerts".into()),
        _ => {}
    }
    let two_way = rest.strip_prefix("a1_channel.");
    let app = match two_way.unwrap_or(rest).split(['_', '.']).next()? {
        "teams" => "Teams",
        "telegram" => "Telegram",
        "slack" => "Slack",
        _ => return None,
    };
    if two_way.is_some() {
        return named(format!("{app} 대화 연결 설정 변경"), format!("Changed the chat connection to {app}"));
    }
    match rest.split_once('_')?.1 {
        "test_delivery" => named(format!("{app} 시험 메시지 보내기"), format!("Sent a test message to {app}")),
        "breaker_update" => named(format!("{app} 보내기 멈춤 상태 변경"), format!("Changed whether messages to {app} are paused")),
        _ => None,
    }
}

fn monitoring(topic: &str) -> (&'static str, &'static str) {
    match topic {
        "egress_address" => ("허용된 외부 주소", "allowed outside address"),
        "ai_model" => ("허용된 AI 모델", "allowed AI model"),
        "ai_sku" => ("허용된 AI 용량 종류", "allowed AI capacity"),
        "ai_subscription" => ("AI를 쓸 수 있는 구독", "subscription that may use AI"),
        "ai_region" => ("AI를 쓸 수 있는 지역", "region that may use AI"),
        "emergency_account" => ("비상용 계정", "emergency account"),
        "slot_name" => ("배포 슬롯 이름", "deployment slot"),
        "web_job" => ("WebJob", "WebJob"),
        "key_vault_caller" => ("Key Vault 사용 계정", "caller of a key vault"),
        "egress_volume_mb" => ("외부 전송량 한도", "limit of outbound data"),
        "mass_delete" => ("대량 삭제 기준", "limit of deletions"),
        "secret_reads" => ("비밀 읽기 기준", "limit of secret reads"),
        "log_retention_days" => ("로그 보관 기간", "retention of logs"),
        "work_hours" => ("업무 시간", "working hours"),
        "work_weekdays_only" => ("업무 요일", "working days"),
        "none" => ("감시 기준을 비워 둔 채로 확인", "Confirmed an empty monitoring list"),
        _ => ("기타 기준", "other"),
    }
}

fn azure(topic: &str, phase: &str) -> Label {
    let (ko, en) = match topic {
        "activity" => ("Azure 활동 로그 수집", "Azure activity log collection"),
        "entra" => ("로그인 기록 수집", "sign-in log collection"),
        "resources" => ("리소스 보안 로그 수집", "security log collection"),
        "flow" => ("네트워크 흐름 로그 수집", "flow log collection"),
        "budget" => ("Azure 비용 예산", "Azure budget"),
        "defender" => ("Defender 요금제", "Defender plan"),
        "policy" => ("점검용 Azure 정책", "audit policy"),
        "access" => ("FDAI의 Azure 권한", "Azure rights of FDAI"),
        "software" => ("VM 소프트웨어 점검", "software check of VMs"),
        _ => ("기타", "other"),
    };
    let (ko_end, en_end) = match phase {
        "started" => ("켜기 시작", "started to turn on"),
        "applied" => ("켜기", "turned on"),
        "failed" => ("켜기 실패", "could not be turned on"),
        "undo_started" => ("끄기 시작", "started to turn off"),
        "undone" => ("끄기", "turned off"),
        _ => ("변경", "changed"),
    };
    Label { area: if topic == "access" { "access" } else { "settings" }, ko: format!("{ko} {ko_end}"), en: format!("{en} {en_end}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_belongs_to_an_area_and_never_shows_a_bare_code() {
        for kind in ["operations.hil.decision", "alert.mute", "settings.environment.set", "governance.azure_setting_changed", "settings.logs.policy.applied",
            "settings.mcp_connection.turned_on", "operations.alert.expected_work", "something.new", "governance.monitoring_setting_changed"] {
            let label = label_of(kind, "", "");
            assert!(AREAS.contains(&label.area), "{kind}");
            assert!(label.ko.chars().any(|c| ('가'..='힣').contains(&c)), "{kind}: {}", label.ko);
            assert!(!label.en.chars().any(|c| ('가'..='힣').contains(&c)), "{kind}: {}", label.en);
        }
        assert_eq!(label_of("operations.hil.decision", "approve", "").ko, "조치 승인");
        assert_eq!(label_of("operations.hil.decision", "reject", "").ko, "조치 거절");
        assert_eq!(label_of("governance.monitoring_setting_changed", "off", "ai_model").ko, "감시 기준에서 제거: 허용된 AI 모델");
        assert_eq!(label_of("settings.logs.policy.undone", "", "").ko, "점검용 Azure 정책 끄기");
        assert!(label_of("alert.mute", "", "").has("알림 끄기"));
    }
}
