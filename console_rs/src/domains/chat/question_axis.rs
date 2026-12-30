// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which single count a question is about: open findings per severity, resources per region, ...
//!
//! The axis selects both the count in the evidence and the chart, so the two always match. A
//! question that names no axis gets no chart, which is better than a chart about something else.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuestionAxis {
    IncidentSeverity,
    IncidentState,
    IncidentArea,
    FindingSeverity,
    FindingRule,
    FindingResource,
    AlertCategory,
    AlertSeverity,
    ApprovalStatus,
    ResourceGroup,
    Region,
    Subscription,
    ResourceType,
    ResourceState,
    Attachment,
    Changes,
}

/// The period that a question about changes covers. Days are KST days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChangeWindow {
    Last24Hours,
    Today,
    Yesterday,
    /// This many days up to and including today.
    Days(usize),
}

/// Days of daily change counts that the evidence holds.
const MAX_CHANGE_DAYS: usize = 31;

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

fn has_word(low: &str, words: &[&str]) -> bool {
    low.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| words.contains(&w))
}

/// Asks to see something drawn.
pub(super) fn asks_for_a_drawing(low: &str) -> bool {
    has_any(low, &["차트", "그래프", "시각화", "그려", "도표", "타임라인", "visuali"])
        || has_word(low, &["chart", "charts", "graph", "graphs", "plot", "draw", "timeline"])
}

/// Asks for one number per group, or for the largest groups.
fn asks_per_group(low: &str) -> bool {
    let without_other_words = ["특별", "개별", "별도", "별로 안", "식별", "구별", "선별"]
        .iter()
        .fold(low.to_string(), |text, word| text.replace(word, ""));
    without_other_words.contains('별')
        || has_any(low, &["분포", "비교", "상위", "순위", "가장 많", "제일 많", "비율", "breakdown", "distribution", "compare"])
        || has_word(low, &["by", "per", "top", "most", "each"])
}

fn asks_how_many(low: &str) -> bool {
    has_any(low, &["몇 개", "몇개", "몇 건", "몇건", "몇 대", "몇대", "개수", "갯수", "건수", "얼마나", "how many", "number of"])
}

/// Asks for a meaning or a cause. A count does not answer that.
fn asks_why_or_what(low: &str) -> bool {
    has_any(low, &["뭐가 달라", "무엇이 달라", "차이", "의미", "무슨 뜻", "왜", "원인", "중요한지", "설명해", "difference", "what is a", "explain", "root cause"])
        || has_word(low, &["why", "mean", "means"])
}

/// These ledgers hold no count that this module can group, and no graph either.
pub(super) fn is_about_another_ledger(prompt: &str, low: &str) -> bool {
    is_iam_identity_prompt(prompt)
        || is_code_security_prompt(prompt)
        || is_non_azure_cloud_query(prompt)
        || super::live_monitor_briefing::is_unmeasured_telemetry_prompt(prompt)
        || has_any(low, &["비용", "과금", "청구", "요금", "예산", "감사", "실시간", "예측", "전망", "메모리", "billing", "forecast"])
        || has_word(low, &["cost", "costs", "budget", "invoice", "spend", "audit", "cpu", "memory", "predict"])
}

fn asks_about_changes(low: &str) -> bool {
    has_any(
        low,
        &["변경", "새로 생", "새로 만", "새로 추가", "생성된", "추가된", "삭제된", "지워진", "사라진", "바뀐", "타임라인"],
    ) || has_word(low, &["changed", "changes", "created", "deleted", "removed", "timeline"])
}

pub(super) fn change_window(low: &str) -> ChangeWindow {
    if has_any(low, &["어제"]) || has_word(low, &["yesterday"]) {
        return ChangeWindow::Yesterday;
    }
    if low.contains("오늘") || has_word(low, &["today"]) {
        return ChangeWindow::Today;
    }
    if has_any(low, &["한 달", "한달", "지난달", "last month"]) {
        return ChangeWindow::Days(MAX_CHANGE_DAYS - 1);
    }
    if has_any(low, &["일주일", "지난주", "이번 주", "last week", "past week", "this week"]) {
        return ChangeWindow::Days(7);
    }
    let days = number_before(low, "일").or_else(|| number_before(low, "day"));
    match days {
        Some(1) | None => ChangeWindow::Last24Hours,
        Some(days) => ChangeWindow::Days(days.min(MAX_CHANGE_DAYS)),
    }
}

/// The number that stands directly before `unit`, as in "최근 7일" or "last 7 days".
fn number_before(low: &str, unit: &str) -> Option<usize> {
    low.match_indices(unit).find_map(|(at, _)| {
        let head = low[..at].trim_end_matches([' ', '-']);
        let digits = head.len() - head.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        head[head.len() - digits..].parse().ok()
    })
}

/// How many groups the question asks for, as in "상위 5개", "top 5" or "리소스 5개".
pub(super) fn asked_group_count(prompt: &str) -> Option<usize> {
    let low = prompt.to_ascii_lowercase();
    let after = ["상위", "top"].iter().find_map(|word| {
        let tail = low.split_once(word)?.1.trim_start_matches([' ', '-']);
        let end = tail.find(|c: char| !c.is_ascii_digit()).unwrap_or(tail.len());
        tail[..end].parse::<usize>().ok()
    });
    after
        .or_else(|| number_before(&low, "개"))
        .filter(|n| (1..=50).contains(n))
}

/// The axis of one question text. `named_target` says that the text names one resource or incident,
/// so a count over everything does not answer it.
fn axis_of(prompt: &str, named_target: bool) -> Option<QuestionAxis> {
    let low = prompt.to_ascii_lowercase();
    if named_target || is_about_another_ledger(prompt, &low) || asks_about_relations(prompt, &low) {
        return None;
    }
    let drawing = asks_for_a_drawing(&low);
    if asks_why_or_what(&low) && !drawing {
        return None;
    }
    let grouped = drawing || asks_per_group(&low);
    let counted = grouped || asks_how_many(&low);
    let severity = has_any(&low, &["심각도", "severity", "severities"]);
    let per_severity = has_any(&low, &["심각도별", "심각도 별", "by severity", "per severity"]);
    let state = low.contains("상태") || has_word(&low, &["state", "states", "status", "statuses"]);

    if has_any(&low, &["위반", "발견", "탐지 항목", "미준수", "finding", "violation", "noncomplian", "non-complian"]) {
        // "규칙 위반" names the subject, so only another "규칙" asks for a count per rule.
        let rest = low.replace("규칙 위반", "").replace("규칙위반", "").replace("rule violation", "");
        if per_severity {
            return counted.then_some(QuestionAxis::FindingSeverity);
        }
        if counted && (rest.contains("규칙") || has_word(&rest, &["rule", "rules"])) {
            return Some(QuestionAxis::FindingRule);
        }
        if counted && has_any(&rest, &["리소스", "자원", "resource"]) {
            return Some(QuestionAxis::FindingResource);
        }
        return counted.then_some(QuestionAxis::FindingSeverity);
    }
    if low.contains("승인") || has_word(&low, &["approval", "approvals", "hil"]) {
        return counted.then_some(QuestionAxis::ApprovalStatus);
    }
    if is_operational_alert_prompt(prompt) {
        let axis = if severity { QuestionAxis::AlertSeverity } else { QuestionAxis::AlertCategory };
        return counted.then_some(axis);
    }
    if has_any(&low, &["인시던트", "장애", "incident"]) {
        let closed = has_any(&low, &["종료", "해결된", "닫힌", "마감"]) || has_word(&low, &["closed", "resolved"]);
        if !grouped || closed {
            return None;
        }
        return Some(if severity {
            QuestionAxis::IncidentSeverity
        } else if state && has_any(&low, &["상태별", "상태 별", "by state", "by status"]) {
            QuestionAxis::IncidentState
        } else if has_any(&low, &["영역", "분야", "area", "vertical", "domain"]) {
            QuestionAxis::IncidentArea
        } else {
            QuestionAxis::IncidentSeverity
        });
    }
    if asks_about_changes(&low) {
        return Some(QuestionAxis::Changes);
    }

    let types = infer_prompt_resource_type_hints(prompt);
    if !types.is_empty()
        && has_any(&low, &["연결 안", "연결되지", "연결 여부", "미사용", "안 쓰", "쓰지 않", "고아", "unattached", "unused", "orphan", "not attached"])
    {
        return Some(QuestionAxis::Attachment);
    }
    if counted {
        if has_any(&low, &["리전", "지역", "region", "location"]) {
            return Some(QuestionAxis::Region);
        }
        if has_any(&low, &["리소스 그룹", "리소스그룹", "resource group"]) {
            return Some(QuestionAxis::ResourceGroup);
        }
        if has_any(&low, &["구독", "subscription"]) {
            return Some(QuestionAxis::Subscription);
        }
    }
    if grouped
        && (has_any(&low, &["유형", "종류", "타입"]) || has_word(&low, &["type", "types", "kind", "kinds"]))
    {
        return Some(QuestionAxis::ResourceType);
    }
    if !types.is_empty() && (state || infer_prompt_state_filter(prompt).is_some()) {
        return Some(QuestionAxis::ResourceState);
    }
    if grouped && state && has_any(&low, &["리소스", "resource"]) {
        return Some(QuestionAxis::ResourceState);
    }
    let whole_estate = has_any(
        &low,
        &["전체 현황", "인벤토리", "리소스 현황", "리소스 분포", "전체 리소스", "inventory", "overview", "all resources"],
    );
    (types.is_empty() && whole_estate).then_some(QuestionAxis::ResourceType)
}

/// The axis of this turn and the text that names its subject. "Show that as a chart" names no
/// subject, so the previous question does.
pub(super) fn question_axis<'a>(
    req: &'a ParsedStreamRequest,
    ev: &ChatDbEvidence,
) -> Option<(QuestionAxis, &'a str)> {
    if req.mutation_blocked || is_clean_conversational_or_meta_prompt(&req.prompt) {
        return None;
    }
    let named = !ev.census.named_targets.is_empty();
    if let Some(axis) = axis_of(&req.prompt, named) {
        return Some((axis, &req.prompt));
    }
    let previous = req.prior_user_prompt.as_deref()?;
    if named || !only_asks_for_a_drawing(&req.prompt) {
        return None;
    }
    let previous_names_one = !crate::repos::chat::named_target_tokens(previous).is_empty();
    axis_of(previous, previous_names_one).map(|axis| (axis, previous))
}

/// The list that a follow-up such as "why does that rule matter?" points back to.
pub(super) fn earlier_list_axis<'a>(
    req: &'a ParsedStreamRequest,
    ev: &ChatDbEvidence,
) -> Option<(QuestionAxis, &'a str)> {
    if req.mutation_blocked || !ev.census.named_targets.is_empty() || !points_back(&req.prompt) {
        return None;
    }
    let previous = req.prior_user_prompt.as_deref()?;
    let previous_names_one = !crate::repos::chat::named_target_tokens(previous).is_empty();
    axis_of(previous, previous_names_one).map(|axis| (axis, previous))
}

fn points_back(prompt: &str) -> bool {
    let low = prompt.to_ascii_lowercase();
    asks_why_or_what(&low)
        && axis_of(prompt, false).is_none()
        && (["그", "이", "저", "위", "해당", "방금", "앞의"].iter().any(|w| low.split_whitespace().any(|t| t == *w))
            || has_word(&low, &["that", "this", "those", "these", "it", "they"]))
}

/// The text that decides which ledgers to read: the previous question for "show that as a chart".
pub(super) fn subject_text(req: &ParsedStreamRequest) -> &str {
    let prompt = req.prompt.as_str();
    match req.prior_user_prompt.as_deref() {
        Some(previous) if only_asks_for_a_drawing(prompt) && axis_of(prompt, false).is_none() => previous,
        _ => prompt,
    }
}

fn only_asks_for_a_drawing(prompt: &str) -> bool {
    asks_for_a_drawing(&prompt.to_ascii_lowercase()) && prompt.chars().count() <= 40
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(prompt: &str) -> Option<QuestionAxis> {
        axis_of(prompt, !crate::repos::chat::named_target_tokens(prompt).is_empty())
    }

    #[test]
    fn each_question_selects_the_count_that_it_asks_for() {
        use QuestionAxis::*;
        for (prompt, expected) in [
            ("리소스 그룹별 리소스 수 상위 10개를 막대 차트로 보여줘", ResourceGroup),
            ("리전별 리소스 분포를 차트로 보여줘", Region),
            ("리소스 유형별 개수를 그래프로 그려줘", ResourceType),
            ("구독별 리소스 수를 비교해 줘", Subscription),
            ("VM 상태별 대수를 차트로 보여줘", ResourceState),
            ("실패 상태 리소스를 유형별로 정리해 줘", ResourceType),
            ("퍼블릭 IP는 몇 개고 연결 안 된 건 몇 개야?", Attachment),
            ("진행 중인 인시던트를 심각도별 차트로 보여줘", IncidentSeverity),
            ("규칙 위반을 심각도별로 몇 건인지 차트로 보여줘", FindingSeverity),
            ("규칙 위반이 가장 많은 리소스 5개 알려줘", FindingResource),
            ("high 심각도 규칙 위반 상위 규칙 5개와 건수 알려줘", FindingRule),
            ("운영 알림을 종류별로 차트로 보여줘", AlertCategory),
            ("승인 요청을 상태별 차트로 보여줘", ApprovalStatus),
            ("최근 24시간 리소스 변경 타임라인을 보여줘", Changes),
            ("오늘 새로 생긴 리소스가 있어?", Changes),
            ("전체 현황 대시보드처럼 보여줘", ResourceType),
            ("Show a chart of open incidents by severity", IncidentSeverity),
            ("Which resource groups have the most resources? Show the top 5 as a bar chart", ResourceGroup),
            ("What changed in the last 24 hours?", Changes),
        ] {
            assert_eq!(axis(prompt), Some(expected), "{prompt}");
        }
    }

    #[test]
    fn a_why_question_can_point_back_to_the_list_before_it() {
        for prompt in ["그 규칙이 왜 중요한지 설명해 줘", "Why does that rule matter?"] {
            assert!(points_back(prompt), "{prompt}");
        }
        for prompt in ["왜 중지됐어?", "그 규칙만 다시 보여줘", "그 차트를 심각도별로 다시 그려줘"] {
            assert!(!points_back(prompt), "{prompt}");
        }
    }

    #[test]
    fn a_question_without_a_matching_count_gets_no_axis() {
        for prompt in [
            "최근 7일 동안 종료된 인시던트는 몇 건이야?",
            "지난 1시간 CPU 사용률 추이를 차트로 보여줘",
            "이번 달 비용을 서비스별 차트로 보여줘",
            "발견과 인시던트는 뭐가 달라?",
            "지금 가장 위험한 문제 하나만 골라서 근본 원인을 분석해 줘",
            "sample-app-rg-prd 리소스 그룹의 구성도를 그려줘",
            "그중 리소스 그룹이 rg-sample-docker-wus3인 것만 보여줘",
            "GCP GKE 클러스터 몇 개 있어?",
            "그 규칙이 왜 중요한지 설명해 줘",
            "이 리소스 그룹의 네트워크 실패 영향 범위와 연결 관계 분석해 줘",
        ] {
            assert_eq!(axis(prompt), None, "{prompt}");
        }
    }

    #[test]
    fn periods_and_group_counts_are_read_from_the_question() {
        assert_eq!(change_window("어제 삭제된 리소스 목록"), ChangeWindow::Yesterday);
        assert_eq!(change_window("오늘 새로 생긴 리소스"), ChangeWindow::Today);
        assert_eq!(change_window("최근 7일 변경"), ChangeWindow::Days(7));
        assert_eq!(change_window("changes in the last 14 days"), ChangeWindow::Days(14));
        assert_eq!(change_window("최근 24시간 변경"), ChangeWindow::Last24Hours);
        assert_eq!(asked_group_count("상위 10개를 막대 차트로"), Some(10));
        assert_eq!(asked_group_count("Show the top 5 as a bar chart"), Some(5));
        assert_eq!(asked_group_count("위반이 가장 많은 리소스 5개 알려줘"), Some(5));
        assert_eq!(asked_group_count("리전별 리소스 분포"), None);
    }
}
