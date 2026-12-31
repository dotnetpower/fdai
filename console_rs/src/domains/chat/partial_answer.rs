// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The answer to a question that nothing could read: no model planned it, and its words name no kind of
//! record. The general evidence then holds only a part of the records, so no number of it is a total.

use super::*;

/// Words of a question, with the panel and the address of the screen that holds the complete records.
const SCREENS: [(&[&str], &str, &str, &str, &str); 9] = [
    (&["지표", "cpu", "메모리", "느려", "느린", "응답", "오류", "로그", "metric", "memory", "slow", "latency", "error", "log"], "live", "/operations/live", "실시간 모니터링", "Live monitoring"),
    (&["배포", "바꾸", "바꿨", "바뀐", "변경", "삭제", "생성", "누가", "deploy", "change", "deleted", "created", "who"], "change-history", "/operations/change-history", "변경 기록", "Change history"),
    (&["권한", "역할", "연결", "관계", "의존", "access", "role", "depend", "connected"], "ontology", "/governance/ontology", "온톨로지", "Ontology"),
    (&["에이전트", "agent"], "agents", "/agents", "에이전트 현황", "Agent fleet"),
    (&["문서", "런북", "document", "runbook"], "documents", "/governance/documents", "운영 문서", "Operating documents"),
    (&["감사", "이력", "audit", "history"], "audit", "/evidence/audit", "감사 로그", "Audit log"),
    (&["규칙", "정책", "rule", "policy"], "rules", "/governance/rules", "운영 규칙", "Operating rules"),
    (&["리소스", "vm", "서버", "구독", "네트워크", "디스크", "스토리지", "데이터베이스", "db", "resource", "server", "subscription", "network", "disk", "storage", "database"], "resources", "/overview/resources", "리소스 현황", "Resource overview"),
    (&[""], "dashboard", "/overview/dashboard", "대시보드", "Dashboard"),
];

const ASKS_FOR_NUMBER: [&str; 8] = ["몇", "개수", "건수", "얼마", "총 ", "how many", "how much", "number of"];
const ADMITS: [&str; 12] = ["수 없", "않았", "알 수", "미측정", "어렵", "cannot", "can't", "can’t", "could not", "not measured", "does not", "unable"];
const ONLY_FOR_NUMBERS: &str = "- This question asks for a number. Answer first that the records do not give this number, then name at most three examples without counting them.\n";

/// What the model has to know about the general evidence. It stands after the evidence.
const RULE: &str = "\n\n[PARTIAL RECORDS]\n- The question could not be analysed, so the records above were picked by single words. They are only a part, and they may be about something else.\n- Never give a count, a total, a sum, a share or a highest or lowest value as the answer, and never say that there is none, that something is 0 or did not happen, or that all is well. A zero in these records only means that nothing was read. This rule comes before every other rule about numbers.\n- Say in one or two sentences what the records that fit the question show, as examples with their names. When none fits, say that the answer could not be determined. The reader is told where the complete records are, so do not name a screen.\n";

/// Whether the answer rests on the general evidence only.
/// The events of Azure Service Health are read completely, so an answer from them is none of these.
pub(super) fn applies(wants_plan: bool, planned: Option<&PlannedEvidence>, uses_general_evidence: bool, tools: &AutonomousToolBundle, req: &ParsedStreamRequest) -> bool {
    wants_plan && planned.is_none() && tools.service_health_summary.is_none() && uses_general_evidence && !req.mutation_blocked
}

fn screen_for(question: &str, is_enabled: impl Fn(&str) -> bool) -> Option<(&'static str, &'static str, &'static str)> {
    let question = question.to_lowercase();
    SCREENS
        .iter()
        .find(|(words, panel, ..)| words.iter().any(|w| question.contains(w)) && is_enabled(panel))
        .map(|(_, _, href, ko, en)| (*href, *ko, *en))
}

pub(super) fn rule(question: &str) -> String {
    format!("{RULE}{}", if asks_for_number(question) { ONLY_FOR_NUMBERS } else { "" })
}

fn asks_for_number(question: &str) -> bool {
    let question = question.to_lowercase();
    ASKS_FOR_NUMBER.iter().any(|w| question.contains(w))
}

/// Takes back a number that the model gave all the same: it counted a part of the records.
pub(super) fn without_false_total(question: &str, answer: &mut Option<String>, english: bool) {
    let Some(text) = answer.as_mut().filter(|_| asks_for_number(question)) else { return };
    let said = text.to_lowercase();
    if said.contains(|c: char| c.is_ascii_digit()) && !ADMITS.iter().any(|w| said.contains(w)) {
        *text = String::from(if english {
            "The records that were read do not give this number. Ask again in a moment, or look at the screen above."
        } else {
            "읽은 기록으로는 이 숫자를 확인할 수 없습니다. 잠시 뒤 다시 묻거나 위 화면에서 확인하세요."
        });
    }
}

/// The checks compared the answer with the same part of the records, so it is not marked as confirmed.
pub(super) fn mark(verification: &mut Option<Value>) {
    let is_checked = verification.as_ref().and_then(|v| v["status"].as_str()).is_some_and(|s| s.starts_with("v_claim"));
    if let Some(verification) = verification.as_mut().and_then(Value::as_object_mut).filter(|_| is_checked) {
        verification.insert(String::from("status"), json!("partial_records"));
        verification.insert(String::from("reason_code"), json!("partial_records"));
        verification.remove("checks_completed");
        verification.remove("checks_total");
    }
}

/// The sentence that stands before the answer. `written` is false when no model wrote one.
pub(super) fn notice(question: &str, english: bool, written: bool, is_enabled: impl Fn(&str) -> bool) -> String {
    let screen = screen_for(question, is_enabled);
    let mut out = String::from(match (english, written) {
        (true, true) => "**Only a part of the records was read.** The question could not be analysed, so a number or a \"none\" below can be incomplete.",
        (true, false) => "**This is no answer to the question.** It could not be analysed. Below is only a part of the records, so a number or a \"none\" there can be incomplete.",
        (false, true) => "**일부 기록만 보고 답했습니다.** 질문을 분석하지 못해, 아래 숫자나 '없다'는 내용은 전체를 본 결과가 아닙니다.",
        (false, false) => "**질문의 답을 확인하지 못했습니다.** 질문을 분석하지 못해, 아래에는 일부 기록만 있습니다. 숫자나 '없다'는 내용은 전체를 본 결과가 아닙니다.",
    });
    if let Some((href, ko, en)) = screen {
        out.push_str(&if english { format!(" See the complete records in [{en}]({href}).") } else { format!(" 전체 기록은 [{ko}]({href}) 화면에서 확인하세요.") });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_admits_the_part_and_names_an_open_screen() {
        let said = notice("어제 누가 NSG를 바꿨어?", false, true, |_| true);
        assert!(said.starts_with("**일부 기록만 보고 답했습니다.**") && said.contains("(/operations/change-history)"), "{said}");
        let said = notice("Which VM uses the most memory?", true, false, |_| true);
        assert!(said.contains("no answer") && said.contains("(/operations/live)"), "{said}");
        // A screen that is switched off is not named.
        assert!(notice("규칙이 몇 개야?", false, true, |panel| panel == "dashboard").contains("/overview/dashboard"));
        assert!(!notice("규칙이 몇 개야?", false, true, |_| false).contains("]("));
    }

    #[test]
    fn a_partial_answer_is_not_marked_as_confirmed() {
        let mut found = Some(json!({"status": "v_claim_passed", "checks_completed": 12, "checks_total": 12, "authority": "a"}));
        mark(&mut found);
        assert_eq!(found, Some(json!({"status": "partial_records", "reason_code": "partial_records", "authority": "a"})));
    }

    #[test]
    fn a_counted_part_is_not_given_as_the_total() {
        let shown = |question: &str, answer: &str| {
            let mut answer = Some(answer.to_string());
            without_false_total(question, &mut answer, false);
            answer.unwrap_or_default()
        };
        assert!(shown("운영 VM이 몇 대야?", "운영 VM은 8대입니다.").starts_with("읽은 기록으로는"));
        let honest = "건수는 확인할 수 없습니다. 실패한 리소스는 4건 보입니다.";
        assert_eq!(shown("실패한 배포가 몇 건이야?", honest), honest);
        assert_eq!(shown("느린 서버 있어?", "vm-app-01이 보입니다."), "vm-app-01이 보입니다.");
    }

    #[test]
    fn every_named_screen_has_its_menu_name() {
        let menu: serde_json::Value = serde_json::from_str(include_str!("../../../../config/console-menu-catalog.json")).expect("menu");
        for (_, panel, href, ko, en) in SCREENS {
            let entry = menu["panels"].as_array().and_then(|all| all.iter().find(|p| p["id"] == panel)).expect(panel);
            assert_eq!((entry["path"].as_str(), entry["label_ko"].as_str(), entry["label"].as_str()), (Some(href), Some(ko), Some(en)));
        }
    }
}
