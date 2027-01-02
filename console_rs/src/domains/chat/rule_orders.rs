// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An order to write or delete one rule of a network security group. The person describes the rule in the
//! form, and another one approves it. What the question already says is filled in.

use super::change_judgment::{order_check, request_note, said, Said, SOURCE as PERMISSION};
use super::planned_orders::{action_name, choice, field, name_with_group, PlannedOrder, APPROVAL_REQUEST, SEVERITIES};
use super::*;
use fdai_agents::network_rule::{self, DELETE, NAME, RULE, UPSERT};
use fdai_domain_core::conversation_grounding::evidence_plan::EvidencePlan;

/// Which of the two is asked. The plan names the action twice, and sometimes only once.
pub(super) fn meant(plan: &EvidencePlan) -> Option<&'static str> {
    let is = |action: &str| {
        plan.order.action == action
            || plan.order.action.is_empty() && plan.lookups.iter().any(|lookup| lookup.source == PERMISSION && lookup.act == action)
    };
    [UPSERT, DELETE].into_iter().find(|action| plan.intent == "change_resource" && is(action))
}

/// The words of ASCII letters, digits and the signs of names and addresses, each with its start.
fn words(question: &str) -> Vec<(usize, &str)> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':');
    let mut out = Vec::new();
    let mut start = None;
    for (at, c) in question.char_indices().chain([(question.len(), ' ')]) {
        match (start, fits(c)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                out.push((from, question[from..at].trim_end_matches(['.', ':', '-'])));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// The addresses and address ranges that the question names, in their order.
fn addresses(question: &str) -> Vec<String> {
    let is_address = |word: &str| {
        let (address, length) = word.split_once('/').unwrap_or((word, "0"));
        address.parse::<std::net::IpAddr>().is_ok() && length.parse::<u8>().is_ok_and(|length| length <= 128)
    };
    words(question).into_iter().filter(|(_, word)| is_address(word)).map(|(_, word)| word.to_string()).collect()
}

/// The priority that the question names, such as `우선순위 310` or `priority 310`.
fn priority(question: &str) -> Option<(usize, String)> {
    let lower = question.to_ascii_lowercase();
    let after = ["우선순위", "priority"].iter().filter_map(|word| lower.find(word).map(|at| at + word.len())).min()?;
    let next = words(question).into_iter().find(|(at, word)| *at >= after && word.chars().all(|c| c.is_ascii_digit()))?;
    let near = question[after..next.0].chars().count() <= 6;
    (near && next.1.parse::<u16>().is_ok_and(|n| (100..=4096).contains(&n))).then(|| (next.0, next.1.to_string()))
}

/// The port that the question names, such as `8080 포트`, `TCP 8080` or `port 8000-8100`.
fn port(question: &str) -> String {
    let lower = question.to_lowercase();
    if !["port", "포트", "tcp", "udp"].iter().any(|word| lower.contains(word)) {
        return String::new();
    }
    let other = priority(question).map(|(at, _)| at);
    let is_port = |text: &str| text.parse::<u16>().is_ok_and(|port| port > 0);
    let fits = |word: &str| word.split_once('-').map_or_else(|| is_port(word), |(from, to)| is_port(from) && is_port(to));
    words(question).into_iter().find(|(at, word)| Some(*at) != other && fits(word)).map_or_else(String::new, |(_, word)| word.to_string())
}

/// The name of the rule: in quotation marks, or right beside the word for a rule.
fn rule_name(question: &str) -> String {
    let named = quoted(question);
    if !named.is_empty() {
        return named;
    }
    let lower = question.to_ascii_lowercase();
    // A plain word such as "that" is no name.
    let fits = |word: &str| word.contains(['-', '_']) && network_rule::name(&json!({NAME: word})).is_ok();
    let words = words(question);
    for (at, mark) in ["규칙", "rule"].iter().flat_map(|mark| lower.match_indices(mark)) {
        let after = at + mark.len() + 1;
        let beside = words.iter().filter(|(from, word)| *from == after || from + word.len() + 1 == at);
        if let Some((_, name)) = beside.into_iter().find(|(_, word)| fits(word)) {
            return name.to_string();
        }
    }
    String::new()
}

/// A name that stands in quotation marks.
fn quoted(question: &str) -> String {
    let parts: Vec<&str> = question.split(['`', '\'', '"', '“', '”', '‘', '’']).collect();
    let fits = |part: &&&str| network_rule::name(&json!({NAME: part})).is_ok();
    parts.iter().skip(1).step_by(2).find(fits).map_or(String::new(), |part| (*part).to_string())
}

fn refusal((ko, en): Said) -> PlannedOrder {
    PlannedOrder {
        form: None,
        statement_ko: format!("실행하지 않았습니다. {ko}"),
        statement_en: format!("Nothing was changed. {en}"),
    }
}

/// `groups` are the security groups that the order can mean.
pub(super) fn order(req: &ParsedStreamRequest, plan: &EvidencePlan, action: &'static str, targets: &[String], judged: Option<&Value>) -> PlannedOrder {
    const KIND: &str = "microsoft.network/networksecuritygroups";
    let groups: Vec<&String> = targets.iter().filter(|id| fdai_agents::change::azure_type(id) == KIND).collect();
    if groups.is_empty() {
        return refusal(said(
            "규칙을 바꿀 네트워크 보안 그룹(NSG)을 현재 인벤토리에서 찾지 못했습니다. NSG 이름을 정확히 알려 주세요.",
            "The network security group is not in the current inventory. Give its exact name.",
        ));
    }
    let names: Vec<String> = groups.iter().map(|id| name_with_group(id)).collect();
    let options: Vec<(&str, &str, &str)> = groups.iter().zip(&names).map(|(id, name)| (id.as_str(), name.as_str(), name.as_str())).collect();
    let only = if groups.len() == 1 { groups[0].as_str() } else { "" };
    let writes = action == UPSERT;
    let part = |name: &str| format!("parameters.{RULE}.{name}");
    let mut fields = vec![
        choice("target_resource_ref", ("대상", "Target"), only, &options),
        field(&format!("parameters.{NAME}"), ("규칙 이름", "Name of the rule"), "text", &rule_name(&req.raw_prompt)),
    ];
    if writes {
        let mut order_of = field(&part("priority"), ("우선순위(작을수록 먼저)", "Priority (lower goes first)"), "number", priority(&req.raw_prompt).as_ref().map_or("1000", |(_, number)| number));
        (order_of["min"], order_of["max"]) = (json!(100), json!(4096));
        let lower = req.raw_prompt.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        let outbound = says(&["아웃바운드", "나가는", "outbound"]);
        let protocol = if says(&["udp"]) { "Udp" } else if says(&["icmp", "ping"]) { "Icmp" } else { "Tcp" };
        // With one address, an inbound rule is about where the connection comes from.
        let named = addresses(&req.raw_prompt);
        let (from, to) = match named.as_slice() {
            [] => (None, None),
            [one] if outbound => (None, Some(one.as_str())),
            [one] => (Some(one.as_str()), None),
            [from, to, ..] => (Some(from.as_str()), Some(to.as_str())),
        };
        let allows = ["허용", "열어", "allow", "open"].iter().any(|word| req.raw_prompt.to_lowercase().contains(word));
        fields.extend([
            choice(&part("access"), ("동작", "Action"), if allows { "Allow" } else { "Deny" }, &[("Deny", "차단", "Deny"), ("Allow", "허용", "Allow")]),
            choice(&part("direction"), ("방향", "Direction"), if outbound { "Outbound" } else { "Inbound" }, &[("Inbound", "들어오는 연결", "Inbound"), ("Outbound", "나가는 연결", "Outbound")]),
            choice(&part("protocol"), ("프로토콜", "Protocol"), protocol, &[("Tcp", "TCP", "TCP"), ("Udp", "UDP", "UDP"), ("Icmp", "ICMP", "ICMP"), ("*", "모두", "Any")]),
            field(&part("source_address_prefix"), ("출발지(IP 대역, 서비스 태그, *)", "Source (address range, service tag, *)"), "text", from.unwrap_or(if outbound { "*" } else if allows { "" } else { "Internet" })),
            field(&part("source_port_range"), ("출발지 포트", "Source port"), "text", "*"),
            field(&part("destination_address_prefix"), ("목적지(IP 대역, 서비스 태그, *)", "Destination (address range, service tag, *)"), "text", to.unwrap_or("*")),
            field(&part("destination_port_range"), ("목적지 포트(예: 8080, 8000-8100)", "Destination port (such as 8080 or 8000-8100)"), "text", &port(&req.raw_prompt)),
            order_of,
        ]);
    }
    fields.extend([
        choice("mode", ("승인되면", "When approved"), "enforce", &[
            ("enforce", "실제로 실행", "Carry it out"),
            ("shadow", "실행하지 않고 결과만 기록", "Record the outcome without a change"),
        ]),
        choice("severity", ("중요도", "Severity"), "medium", &SEVERITIES),
        field("reason", ("이유", "Reason"), "textarea", req.raw_prompt.trim()),
    ]);
    let summary = |english| request_note(&order_check(judged, action, english), english);
    let (name_ko, name_en) = action_name(action);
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
            "action_type": action,
            "rollback_ref": "바꾸기 전의 규칙으로 복원",
            "stop_condition": format!("조치 유형 {action}에 정해진 조건"),
            "blast_radius": "선택한 네트워크 보안 그룹 1개",
            "dry_run_summary": summary(false),
            "dry_run_summary_en": summary(true),
            "parameters": {},
        },
        "fields": fields,
    });
    let (does_ko, does_en) = if writes {
        ("같은 이름의 규칙이 있으면 그 규칙을 바꾸고, 없으면 새로 추가합니다. 인터넷에 원격 접속 포트(22, 3389)를 여는 규칙이나, 다른 규칙과 우선순위가 같은 규칙은 만들지 않습니다.",
         "A rule with the same name is replaced, and otherwise a new one is added. FDAI writes no rule that opens remote access (22, 3389) to the internet or that has the priority of another rule.")
    } else {
        ("이름이 같은 규칙 하나만 지웁니다.", "Only the one rule with this name is deleted.")
    };
    PlannedOrder {
        form: Some(form),
        statement_ko: format!("아직 실행하지 않았습니다. 아래 내용을 확인하고 보내면 승인 요청으로 등록됩니다. {does_ko} 다른 규칙은 그대로 두고, 되돌리면 이전 규칙으로 돌아갑니다.\n\n{}", order_check(judged, action, false)),
        statement_en: format!("Nothing was changed yet. Check the values below and send them to register an approval request. {does_en} Every other rule stays, and undoing it brings the earlier rule back.\n\n{}", order_check(judged, action, true)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use fdai_domain_core::conversation_grounding::evidence_plan::PlanOrder;

    const GROUP: &str = "scope-1/resource-group/rg/providers/microsoft.network/networksecuritygroups/nsg-web";

    fn ask(question: &str, action: &str, targets: &[&str]) -> PlannedOrder {
        let req = parse_stream_request(&json!({"message": question, "request_id": "req-1", "session_id": "conv-1"}));
        let plan = EvidencePlan {
            intent: String::from("change_resource"),
            order: PlanOrder { action: action.to_string(), ..Default::default() },
            ..Default::default()
        };
        let targets: Vec<String> = targets.iter().map(ToString::to_string).collect();
        order(&req, &plan, meant(&plan).unwrap(), &targets, None)
    }

    /// What the form sends when nobody changes a value.
    fn sent(order: &PlannedOrder) -> Value {
        let mut rule = json!({});
        let mut name = Value::Null;
        for field in order.form.as_ref().unwrap()["fields"].as_array().unwrap() {
            let value = if field["type"] == "number" { json!(field["value"].as_str().unwrap().parse::<u64>().unwrap()) } else { field["value"].clone() };
            match field["key"].as_str().unwrap().split('.').collect::<Vec<_>>().as_slice() {
                ["parameters", _, part] => rule[*part] = value,
                ["parameters", _] => name = value,
                _ => {}
            }
        }
        json!({NAME: name, RULE: rule})
    }

    #[test]
    fn the_form_has_a_complete_rule_with_what_the_question_says() {
        let order = ask("nsg-web에서 인터넷의 8080 포트를 차단하는 규칙 'close-8080'을 추가해줘", UPSERT, &[GROUP]);
        let parameters = sent(&order);
        assert_eq!(network_rule::name(&parameters).unwrap(), "close-8080");
        let rule = network_rule::wanted(&parameters).unwrap();
        assert_eq!((&rule["access"], &rule["destinationPortRange"]), (&json!("Deny"), &json!("8080")));
        let open = ask("nsg-web에 443 포트를 여는 허용 규칙을 추가해줘", UPSERT, &[GROUP]);
        assert!(network_rule::wanted(&sent(&open)).is_err(), "the person has to say for whom");
        // Every value of the question is in the form, and no part of an address is taken for a port.
        let full = ask("nsg-web에 10.1.0.0/16에서 오는 TCP 8443을 막는 인바운드 규칙 block-8443을 우선순위 310으로 추가해줘", UPSERT, &[GROUP]);
        let parameters = sent(&full);
        assert_eq!(parameters[NAME], "block-8443");
        let rule = &parameters[RULE];
        assert_eq!([&rule["source_address_prefix"], &rule["destination_port_range"], &rule["priority"], &rule["access"]],
            [&json!("10.1.0.0/16"), &json!("8443"), &json!(310), &json!("Deny")]);
        let out = ask("nsg-web: deny outbound UDP ports 8000-8100 to 10.2.0.4, rule that has priority 200", UPSERT, &[GROUP]);
        let parameters = sent(&out);
        let rule = &parameters[RULE];
        assert_eq!([&parameters[NAME], &rule["direction"], &rule["protocol"], &rule["destination_address_prefix"], &rule["destination_port_range"], &rule["priority"]],
            [&json!(""), &json!("Outbound"), &json!("Udp"), &json!("10.2.0.4"), &json!("8000-8100"), &json!(200)]);
        assert_eq!([rule_name("nsg-web에서 block-8443 규칙을 삭제해줘"), rule_name("delete the rule block-8443 from nsg-web"), rule_name("nsg-web의 규칙을 삭제해줘")],
            ["block-8443", "block-8443", ""]);
        let delete = ask("nsg-web에서 'old-rule' 규칙을 지워줘", DELETE, &[GROUP]);
        assert_eq!(network_rule::name(&sent(&delete)).unwrap(), "old-rule");
        assert!(ask("vm-1 규칙을 지워줘", DELETE, &["scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1"]).form.is_none());
    }
}
