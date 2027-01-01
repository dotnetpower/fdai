// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An order to change how long a Log Analytics workspace keeps its logs. The person gives the number of
//! days, and another one approves it.

use super::change_judgment::{order_check, request_note, SOURCE as PERMISSION};
use super::planned_orders::{action_name, choice, field, name_with_group, PlannedOrder, APPROVAL_REQUEST, SEVERITIES};
use super::*;
use fdai_agents::change::{azure_type, RETENTION};
use fdai_agents::diagnostics::WORKSPACES;
use fdai_domain_core::conversation_grounding::evidence_plan::EvidencePlan;

pub(super) fn is_meant(plan: &EvidencePlan) -> bool {
    let checked = || plan.lookups.iter().any(|lookup| lookup.source == PERMISSION && lookup.act == RETENTION);
    plan.intent == "change_resource" && (plan.order.action == RETENTION || plan.order.action.is_empty() && checked())
}

/// The number of days in the question, such as `90일` or `90 days`. Of several, the last one is the wish.
fn days(question: &str) -> String {
    let question = question.to_lowercase();
    let unit = |rest: &str| ["일", "day"].iter().any(|unit| rest.trim_start().starts_with(unit));
    let parts = question.split_inclusive(|c: char| !c.is_ascii_digit());
    let (mut found, mut at) = (String::new(), 0);
    for part in parts {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.parse::<u32>().is_ok_and(|days| (30..=730).contains(&days)) && unit(&question[at + digits.len()..]) {
            found.clone_from(&digits);
        }
        at += part.len();
    }
    found
}

pub(super) fn order(req: &ParsedStreamRequest, plan: &EvidencePlan, targets: &[String], judged: Option<&Value>) -> PlannedOrder {
    let workspaces: Vec<&String> = targets.iter().filter(|id| azure_type(id) == WORKSPACES).collect();
    if workspaces.is_empty() {
        return PlannedOrder {
            form: None,
            statement_ko: String::from("실행하지 않았습니다. 보관 기간을 바꿀 Log Analytics 작업 영역을 현재 인벤토리에서 찾지 못했습니다. 작업 영역 이름을 정확히 알려 주세요."),
            statement_en: String::from("Nothing was changed. The Log Analytics workspace is not in the current inventory. Give its exact name."),
        };
    }
    let names: Vec<String> = workspaces.iter().map(|id| name_with_group(id)).collect();
    let options: Vec<(&str, &str, &str)> = workspaces.iter().zip(&names).map(|(id, name)| (id.as_str(), name.as_str(), name.as_str())).collect();
    let only = if workspaces.len() == 1 { workspaces[0].as_str() } else { "" };
    let mut kept = field("parameters.retention_days", ("보관할 일수(30~730)", "Days to keep (30 to 730)"), "number", &days(&req.raw_prompt));
    (kept["min"], kept["max"]) = (json!(30), json!(730));
    let summary = |english| request_note(&order_check(judged, RETENTION, english), english);
    let (name_ko, name_en) = action_name(RETENTION);
    let form = json!({
        "kind": "order",
        "order": plan.intent,
        "title_ko": format!("{name_ko} 승인 요청"),
        "title_en": format!("Request approval: {name_en}"),
        "note_ko": "보내면 승인 요청 목록에 올라갑니다. 다른 사람이 승인해야 하고, 승인 뒤에도 실행 조건을 통과해야 실제로 바뀝니다.",
        "note_en": "This goes to the approval queue. Another person must approve it, and the change must still pass the execution checks.",
        "submit_ko": "승인 요청 보내기",
        "submit_en": "Send for approval",
        "endpoint": APPROVAL_REQUEST,
        "body": {
            "correlation_id": format!("chat-{}", req.request_id),
            "idempotency_key": format!("chat-order-{}", req.request_id),
            "title": plan.reading,
            "action_type": RETENTION,
            "rollback_ref": "바꾸기 전의 보관 기간으로 복원",
            "stop_condition": format!("조치 유형 {RETENTION}에 정해진 조건"),
            "blast_radius": "선택한 작업 영역 1개",
            "dry_run_summary": summary(false),
            "dry_run_summary_en": summary(true),
            "parameters": {},
        },
        "fields": [
            choice("target_resource_ref", ("대상", "Target"), only, &options),
            kept,
            choice("mode", ("승인되면", "When approved"), "enforce", &[
                ("enforce", "실제로 실행", "Carry it out"),
                ("shadow", "실행하지 않고 결과만 기록", "Record the outcome without a change"),
            ]),
            choice("severity", ("중요도", "Severity"), "medium", &SEVERITIES),
            field("reason", ("이유", "Reason"), "textarea", req.raw_prompt.trim()),
        ],
    });
    PlannedOrder {
        form: Some(form),
        statement_ko: format!(
            "아직 실행하지 않았습니다. 아래에서 보관할 일수를 확인하고 보내면 승인 요청으로 등록됩니다. 기간을 줄이면 그보다 오래된 로그가 30일 뒤부터 지워지고, 그 전에 되돌리면 남습니다. 기간을 늘리면 보관 비용이 늘 수 있습니다. 테이블마다 따로 정한 기간은 바뀌지 않습니다.\n\n{}",
            order_check(judged, RETENTION, false)
        ),
        statement_en: format!(
            "Nothing was changed yet. Check the number of days below and send it to register an approval request. With a shorter time, Azure deletes the older logs 30 days later, and undoing it before then keeps them. A longer time can cost more. A table with its own time keeps it.\n\n{}",
            order_check(judged, RETENTION, true)
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use fdai_domain_core::conversation_grounding::evidence_plan::PlanOrder;

    #[test]
    fn the_form_takes_the_wanted_days_from_the_question() {
        for (question, wanted) in [
            ("log-a 로그 보관 기간을 90일로 줄여줘", "90"), ("set log-a from 30 days to 180 days", "180"),
            ("log-a 보관 기간을 바꿔줘", ""), ("5일만 보관해줘", ""), ("vm90 로그를 줄여줘", ""),
        ] {
            assert_eq!(days(question), wanted, "{question}");
        }
        let workspace = format!("scope-1/resource-group/rg/providers/{WORKSPACES}/log-a");
        let req = parse_stream_request(&json!({"message": "log-a를 90일로 줄여줘", "request_id": "req-1", "session_id": "conv-1"}));
        let plan = EvidencePlan {
            intent: String::from("change_resource"),
            order: PlanOrder { action: String::from(RETENTION), ..Default::default() },
            ..Default::default()
        };
        assert!(is_meant(&plan));
        let form = order(&req, &plan, std::slice::from_ref(&workspace), None).form.unwrap();
        assert_eq!((&form["fields"][0]["value"], &form["fields"][1]["value"]), (&json!(workspace), &json!("90")));
        assert!(order(&req, &plan, &[workspace.replace("workspaces", "clusters")], None).form.is_none());
    }
}
