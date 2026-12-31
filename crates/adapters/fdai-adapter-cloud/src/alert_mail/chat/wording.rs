// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Plain titles for the alerts whose records only hold a short English line.

use super::{group, without_values, MailLang};

/// The title and the first sentence, or `None` when the record already says it well.
pub(super) fn known(kind: &str, title: &str, text: &str, lang: MailLang) -> Option<(String, String)> {
    let after = |mark: &str| title.split_once(mark).map(|(_, rest)| rest.trim().to_string()).filter(|rest| !rest.is_empty());
    let own = |ko: &str, en: &str| Some((lang.pick(ko, en).to_string(), String::new()));
    let named = |ko: &str, en: &str, name: String| Some((format!("{}: {name}", lang.pick(ko, en)), String::new()));
    let with = |ko: &str, en: &str, lead: String| Some((lang.pick(ko, en).to_string(), lead));
    if let Some(words) = group::single(kind, title, text, lang) {
        return Some(words);
    }
    match kind {
        // These are written in the language of the alert settings.
        k if k.starts_with("alert_mute_") || matches!(k, "incident_shared" | "approval_waits" | "approval_ends_soon" | "alerts_unanswered" | "problems_still_open") => Some((title.to_string(), text.to_string())),
        "agent_agent_health" => {
            let (name, state) = title.strip_prefix("Agent ")?.split_once(" is ")?;
            match state {
                "stopped" => named("에이전트가 멈췄습니다", "An agent stopped", name.to_string()),
                "slower_than_usual" => named("에이전트가 평소보다 느립니다", "An agent is slower than usual", name.to_string()),
                _ => named("에이전트의 상태가 정상이 아닙니다", "An agent has a problem", name.to_string()),
            }
        }
        "agent_verdict" if title == "The newest backup is older than the objective" => {
            own("가장 최근 백업이 정한 목표보다 오래되었습니다", title)
        }
        "agent_verdict" if title == "A service answers slower than its objective" => {
            own("서비스 응답이 정한 목표보다 느립니다", title)
        }
        "agent_verdict" if title == "A service has more errors than its objective allows" => {
            own("서비스 오류가 정한 목표보다 많습니다", title)
        }
        "agent_verdict" if title == "An incident lasts longer than its objective" => {
            own("인시던트가 정한 복구 시간보다 오래 이어지고 있습니다", title)
        }
        "agent_verdict" => own("에이전트가 스스로 판단하지 못한 이상 신호가 있습니다", "The agents could not judge an unusual signal on their own"),
        "agent_issue" if title == "The oldest audit entries were removed after they were written" => {
            own("가장 오래된 감사 기록이 지워졌습니다", title)
        }
        "agent_issue" if title.starts_with("Audit entry ") && title.contains(" was removed ") => named(
            "지워진 감사 기록",
            "An audit record that was removed",
            title["Audit entry ".len()..].split(' ').next().unwrap_or_default().to_string(),
        ),
        "agent_issue" if title.starts_with("Audit entry ") => named(
            "저장된 뒤에 바뀐 감사 기록",
            "An audit record that was changed after it was written",
            title["Audit entry ".len()..].split(' ').next().unwrap_or_default().to_string(),
        ),
        "metric_stress_critical" => {
            let value = text.split_whitespace().find(|word| word.contains('=') && !word.starts_with('(')).and_then(|word| word.split_once('='));
            let lead = value.map(|(name, value)| format!("{}: {name} {value}", lang.pick("측정값", "Measured"))).unwrap_or_default();
            with("리소스 지표가 위험 수준입니다", "A metric of a resource is critical", lead)
        }
        "log_error_burst" => {
            let lead = title.rsplit_once('(').and_then(|(_, counts)| counts.trim_end_matches(')').split_once('/')).map(|(errors, all)| match lang {
                MailLang::Ko => format!("로그 {all}건 중 {errors}건이 오류입니다."),
                MailLang::En => format!("{errors} of {all} log lines are errors."),
            });
            with("로그 오류가 갑자기 늘었습니다", "Log errors rose suddenly", lead.unwrap_or_default())
        }
        "resource_health_outage" | "resource_health_unavailable" => with(
            "리소스를 사용할 수 없습니다",
            "A resource is not available",
            lang.pick("Azure가 이 리소스를 사용할 수 없는 상태로 보고했습니다.", "Azure reports that this resource is not available.").to_string(),
        ),
        "resource_state_degraded" => with(
            "리소스가 실패 상태입니다",
            "A resource is in a failed state",
            lang.pick("Azure에서 확인한 이 리소스의 상태가 정상이 아닙니다.", "Azure does not show a healthy state for this resource.").to_string(),
        ),
        "fdai_installation_downgrade" => {
            let (from, to) = text.strip_prefix("FDAI went back from version ")?.split_once(". ")?.0.split_once(" to ")?;
            let lead = match lang {
                MailLang::Ko => format!("이전 버전: {from}, 지금 버전: {to}"),
                MailLang::En => format!("It went from version {from} to {to}."),
            };
            with("FDAI를 예전 버전으로 되돌렸습니다", title, lead)
        }
        "fdai_other_installation" => with(
            "이 구독에 다른 FDAI가 설치되고 있습니다",
            title,
            lang.pick("우리 조직이 설치하는 것인지 아직 확인되지 않았습니다.", "Nobody confirmed yet that your organization installs it.").to_string(),
        ),
        "fdai_missed_alerts" => {
            let count: u32 = title.split(' ').next()?.parse().ok()?;
            Some(match lang {
                MailLang::Ko => (
                    format!("이전 버전의 FDAI가 알리지 못한 작업 {count}건"),
                    "업데이트 뒤 최근 7일의 활동 로그를 한 번 다시 확인했습니다. 이미 알린 작업은 뺐습니다.".to_string(),
                ),
                MailLang::En => (
                    format!("{count} acts that an earlier version of FDAI did not report"),
                    "The activity log of the last seven days was checked once more after the update. Acts that were reported before are left out.".to_string(),
                ),
            })
        }
        "service_health_outage" => named("Azure 서비스 장애", "Azure service issue", after(": ")?),
        "service_health_planned_maintenance" => named("Azure 예정된 점검", "Azure planned maintenance", after(": ")?),
        "service_health_advisory" => named("Azure 서비스 공지", "Azure health advisory", after(": ")?),
        "attack_stage_chain" if title == "One actor gained privilege, removed logs, and read credentials" => {
            own("한 계정이 권한을 얻고, 로그를 지우고, 자격 증명을 읽었습니다", title)
        }
        "nsg_risky_port" => own("위험한 포트가 인터넷에 열려 있습니다", "Risky ports are open to the internet"),
        "two_layer_rca" => named("장애 원인을 추정했습니다", "A likely cause was found", after(": ").or_else(|| Some(title.to_string()))?),
        "hot_calibration_drift" => own("예측과 실제 측정값의 차이가 커졌습니다", "Predictions and measurements differ more"),
        "defender_cve_confirmed" => named("취약점이 있는 구성 요소", "A component with a vulnerability", title.to_string()),
        _ => None,
    }
}

/// Title, first sentence and next step of a required check or of an act that a threat rule knows. The Console
/// says the same.
pub(super) fn check(kind: &str, title: &str, text: &str, operation: Option<&str>, lang: MailLang) -> Option<(String, String, String)> {
    let is_act = kind == "activity_threat_hit";
    let done = text.split(" on ").next().filter(|done| is_act && done.contains('/')).map(str::trim);
    let words = fdai_domain_core::alert_words::words_of_check(kind, title, operation.or(done).unwrap_or_default())?;
    let own = |(ko, en): (String, String)| if lang == MailLang::Ko { ko } else { en };
    // Sentences of the check say more than the title, unless they only repeat that it found something.
    let said = without_values(text);
    let is_sentence = said.contains("니다") && !said.contains("탐지") && !said.contains(['=', '/']);
    let lead = if lang == MailLang::Ko && is_sentence {
        said
    } else if is_act || kind.starts_with("fdai.mon.al-") {
        lang.pick("Azure 활동 로그에 기록된 작업입니다.", "The Azure activity log has this action.").to_string()
    } else {
        lang.pick("FDAI의 필수 점검에서 확인했습니다.", "A required check of FDAI found this.").to_string()
    };
    Some((own(words.title), lead, own(words.next)))
}

/// What a person does first when no rule names a fix.
pub(super) fn todo(kind: &str, source: &str, actor: Option<&str>, lang: MailLang) -> String {
    if kind == "fdai_other_installation" {
        return lang
            .pick(
                "우리가 한 설치면 소유자가 콘솔에서 확인하세요. 모르는 설치면 실행 계정의 사용을 막으세요.",
                "If your organization installs it, an Owner confirms it in the Console. If you do not know it, block the account.",
            )
            .to_string();
    }
    if let (Some(actor), MailLang::Ko) = (actor, lang) {
        return format!("{actor} 계정이 직접 한 작업인지 확인하세요. 아니면 계정 사용을 막고 대상 리소스를 점검하세요.");
    }
    if let Some(actor) = actor {
        return format!("Check whether the account {actor} did this on purpose. If not, block the account and check the resource.");
    }
    if let Some((ko, en)) = group::todo(kind) {
        return lang.pick(ko, en).to_string();
    }
    let (ko, en) = match kind {
        k if k.starts_with("fdai.mon.") || k == "activity_threat_hit" => {
            ("계획된 작업인지 확인하세요. 아니면 대상 리소스를 점검하세요.", "Check whether this was planned. If not, check the resource.")
        }
        k if k.starts_with("service_health_") => ("안내된 시간과 영향받는 리소스를 확인하세요.", "Check the announced time and the affected resources."),
        "agent_agent_health" => ("FDAI의 시스템 상태에서 이 에이전트를 확인하세요.", "Check this agent in the system state of FDAI."),
        "agent_issue" => ("FDAI의 감사 기록을 확인하고 누가 바꿨는지 찾으세요.", "Check the audit records of FDAI and find who changed one."),
        "agent_change" => ("콘솔에서 이 변경의 기록과 대상 리소스의 상태를 확인하세요.", "Check the record of this change and the state of its resource in the Console."),
        "fdai_installation_downgrade" => (
            "직접 되돌렸거나 업데이트가 실패해서 되돌아갔다면 할 일이 없습니다. 모르는 일이면 FDAI를 설치한 계정의 사용을 막고 다시 업데이트하세요.",
            "Nothing to do if you did this yourself, or if an update failed and went back. If not, block the account that installed FDAI and update again.",
        ),
        "fdai_missed_alerts" => (
            "콘솔에서 이 알림을 열어 계획된 작업인지 확인하세요. 모르는 작업이면 실행한 계정을 점검하세요.",
            "Open this alert in the Console and check whether the acts were planned. If you do not know one, check its account.",
        ),
        "alert_mute_started" => ("모르는 일이면 콘솔의 꺼 둔 알림에서 다시 켜세요.", "If you do not know about this, turn the alerts on again in the Console."),
        "alert_mute_ended" => ("콘솔의 알림 화면에서 기록된 알림을 확인하세요.", "Check the recorded alerts in the Console."),
        "alert_mute_left" => ("콘솔에서 하나씩 열어 확인하고 고치세요.", "Open each of them in the Console and fix it."),
        "approval_waits" | "approval_ends_soon" => (
            "콘솔의 승인 화면에서 바뀔 내용을 확인하고 승인하거나 거절하세요.",
            "Check on the approvals page of the Console what would change, and approve or refuse it.",
        ),
        "alerts_unanswered" => ("콘솔에서 열어 확인했다고 표시하거나, 인시던트로 올리거나, 알림을 끄세요.", "Open it in the Console and acknowledge it, turn it into an incident, or mute it."),
        "problems_still_open" => ("콘솔에서 하나씩 열어 고치거나, 알고 있는 문제면 알림을 끄세요.", "Open each of them in the Console and fix it, or mute the ones that you accept."),
        "incident_shared" => ("콘솔에서 이 인시던트의 원인과 다음 단계를 확인하세요.", "Check the cause and the next steps of this incident in the Console."),
        "defender_cve_confirmed" => ("고쳐진 버전으로 업데이트하세요.", "Update to a fixed version."),
        _ if matches!(source, "azure_policy" | "defender_for_cloud") => {
            ("리소스 설정을 고치거나, 필요한 설정이면 예외로 등록하세요.", "Fix the setting, or register an exception when it is needed.")
        }
        _ => ("대상 리소스의 상태와 최근 변경을 확인하세요.", "Check the state and the latest changes of the resource."),
    };
    lang.pick(ko, en).to_string()
}
