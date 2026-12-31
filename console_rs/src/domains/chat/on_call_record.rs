// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who takes care of alerts now and next, from the schedule on the alert screen. The owners of the agents are
//! another thing: they are named in the records of the agents. This file only reads.

use super::*;
use crate::repos::chat::LookupResult;
use fdai_adapter_cloud::alert_mail::{epoch_text, MailLang};

pub(super) const SOURCE: &str = "on_call";
const NEXT: usize = 3;

pub(super) async fn record(state: &AppState, english: bool) -> LookupResult {
    compose(&crate::repos::operations::fetch_on_call(&state.db).await, english)
}

fn compose(read: &Value, english: bool) -> LookupResult {
    let mut result = LookupResult {
        source: String::from(SOURCE),
        what: String::from("the on-call schedule for alerts"),
        total: Some(1),
        listed: 1,
        ..LookupResult::default()
    };
    if read["measurement_status"] != "measured" {
        return result.failed();
    }
    let time = |at: &Value| epoch_text(at.as_i64().unwrap_or(0), if english { MailLang::En } else { MailLang::Ko });
    let person = |turn: &Value| {
        let text = |field: &str| turn["person"][field].as_str().unwrap_or_default().to_string();
        let stands = match (turn["stands_in"] == true, english) {
            (false, _) => "",
            (true, true) => ", stands in",
            (true, false) => ", 대신 맡음",
        };
        (text("name"), format!("{} ({}{stands})", text("name"), text("mail")))
    };
    let (now, turns) = (&read["now"], read["turns"].as_array().cloned().unwrap_or_default());
    // One person without a stand-in has one turn that goes on.
    let is_alone = read["schedule"]["people"].as_array().is_some_and(|people| people.len() == 1) && read["schedule"]["stand_ins"].as_array().is_none_or(Vec::is_empty);
    if now.is_object() {
        let (name, who) = person(now);
        let until = if is_alone { String::new() } else if english { format!(", until {}", time(&now["until"])) } else { format!(", {}까지", time(&now["until"])) };
        result.lines.push(if english { format!("- On call now: {who}{until}") } else { format!("- 지금 당번: {who}{until}") });
        result.identifier(&name);
    } else if read["schedule"].is_object() {
        result.lines.push(String::from(if english { "- Nobody is on call now. The first turn has not started." } else { "- 지금은 당번이 없습니다. 첫 교대 시각이 아직 되지 않았습니다." }));
    } else {
        result.lines.push(String::from(if english {
            "- No on-call schedule is set, so nobody is on call. Alerts go only to the connected channels."
        } else {
            "- 당번표를 만들지 않아 지금 당번이 없습니다. 알림은 연결된 채널로만 갑니다."
        }));
    }
    let after = now["until"].as_i64().unwrap_or(i64::MIN);
    for turn in turns.iter().filter(|turn| !is_alone && turn["from"].as_i64().is_some_and(|from| from >= after)).take(NEXT) {
        let (name, who) = person(turn);
        result.lines.push(if english { format!("- Next: {who}, from {}", time(&turn["from"])) } else { format!("- 다음 당번: {who}, {}부터", time(&turn["from"])) });
        result.identifier(&name);
    }
    result.lines.push(String::from(if english {
        "- An approver or an owner changes it on [On call](/operations/alert-quality?list=oncall)."
    } else {
        "- 승인자나 소유자가 [당번](/operations/alert-quality?list=oncall) 화면에서 바꿉니다."
    }));
    result.lines.push(String::from("This schedule alone says who is on call. The owners of the agents (담당·승계) are something else: do not name them or their screen here."));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(name: &str, from: i64, until: i64, stands_in: bool) -> Value {
        json!({ "person": { "name": name, "mail": format!("{name}@example.com") }, "from": from, "until": until, "stands_in": stands_in })
    }

    #[test]
    fn the_person_of_now_and_the_next_ones_are_named() {
        let (kim, lee) = (turn("kim", 0, 86_400, true), turn("lee", 86_400, 172_800, false));
        let read = json!({ "measurement_status": "measured", "now": kim, "turns": [kim, lee], "schedule": { "people": [{}, {}], "stand_ins": [{}] } });
        let text = compose(&read, false).lines.join("\n");
        assert!(text.contains("지금 당번: kim (kim@example.com, 대신 맡음), 1970-01-02 09:00"), "{text}");
        assert!(text.contains("다음 당번: lee (lee@example.com), 1970-01-02 09:00") && text.contains("?list=oncall"), "{text}");
        assert!(!text.contains("다음 당번: kim"), "{text}");
        assert!(compose(&read, true).lines[0].starts_with("- On call now: kim (kim@example.com, stands in), until"));
    }

    #[test]
    fn nobody_a_schedule_that_begins_later_and_a_failed_read_are_told_apart() {
        let none = json!({ "measurement_status": "measured", "now": null, "turns": [], "schedule": null });
        assert!(compose(&none, false).lines[0].contains("당번표를 만들지 않아"));
        let later = json!({ "measurement_status": "measured", "now": null, "turns": [turn("lee", 86_400, 172_800, false)], "schedule": { "people": [{}, {}], "stand_ins": [] } });
        let text = compose(&later, false).lines.join("\n");
        assert!(text.contains("아직 되지 않았습니다") && text.contains("다음 당번: lee"), "{text}");
        assert_eq!(compose(&json!({ "measurement_status": "not-measured" }), false).total, None);
        let alone = json!({ "measurement_status": "measured", "now": turn("kim", 0, 9, false), "turns": [turn("kim", 0, 9, false)], "schedule": { "people": [{}], "stand_ins": [] } });
        assert_eq!(compose(&alone, false).lines[0], "- 지금 당번: kim (kim@example.com)");
    }
}
