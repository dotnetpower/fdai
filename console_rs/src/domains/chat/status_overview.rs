// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The state of everything right now, for a question that names nothing. A new installation has hardly any
//! incident or audit record, but it has resources, alerts, monitoring and a connection to tell about.

use super::*;
use crate::repos::chat::{is_in_place, short_target, LookupResult};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan};

pub(super) const SOURCE: &str = "status";

/// Drops a look at a screen whose text did not come with the question: it would read nothing.
pub(super) fn without_missing_screen(plan: &mut EvidencePlan, screen: &str) {
    if screen.is_empty() {
        plan.lookups.retain(|l| l.source != screen_text::SOURCE);
    }
}

/// A question that no lookup fits, or that names nothing, asks for the general state. The open screen
/// alone would answer only for itself.
pub(super) fn ask_for_status(plan: &mut EvidencePlan) {
    if plan.lookups.iter().any(|l| l.source == SOURCE) {
        return;
    }
    plan.lookups.push(EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() });
}

/// Adds the counts that belong to the general state and that the plan did not ask for itself.
pub(super) fn add_parts(plan: &mut EvidencePlan) {
    if plan.lookups.iter().all(|l| l.source != SOURCE) {
        return;
    }
    for (source, state) in [("alert", "open"), ("incident", "open"), ("resource", "")] {
        if plan.lookups.iter().all(|l| l.source != source) {
            plan.lookups.push(EvidenceLookup {
                source: String::from(source),
                states: (!state.is_empty()).then(|| state.to_string()).into_iter().collect(),
                ..EvidenceLookup::default()
            });
        }
    }
}

/// Words that only ask how things are. A question of nothing else is one about the general state.
const ASKS_FOR_STATE: [&str; 17] = [
    "상태", "상황", "현황", "어때", "괜찮", "정상", "이상", "문제", "state", "status", "ok", "okay", "fine", "healthy", "health", "wrong", "problem",
];
const SAYS_NOTHING_ELSE: [&str; 53] = [
    "지금", "현재", "오늘", "전체", "전반", "우리", "환경", "시스템", "운영", "요약", "정리", "알려", "보여", "말해", "설명", "어떤", "어떻", "무슨", "뭐", "있", "없", "되", "잘", "좀", "해",
    "what", "is", "the", "are", "now", "current", "currently", "right", "overall", "general", "system", "environment", "everything", "anything", "any", "all", "how", "there",
    "show", "me", "tell", "give", "of", "our", "my", "summary", "please", "fdai",
];

/// Whether every word of the question only asks how things are.
pub(super) fn is_general(question: &str) -> bool {
    let question = question.to_lowercase();
    let words: Vec<&str> = question.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // A Korean word carries its ending, an English one stands alone.
    let is = |word: &str, known: &[&str]| known.iter().any(|k| if k.is_ascii() { word == *k } else { word.starts_with(k) });
    words.iter().any(|w| is(w, &ASKS_FOR_STATE)) && words.iter().all(|w| is(w, &ASKS_FOR_STATE) || is(w, &SAYS_NOTHING_ELSE))
}

/// The general state for a question that no model can read now.
pub(super) fn plan_without_model(question: &str) -> Option<PlannedEvidence> {
    if !is_general(question) {
        return None;
    }
    let mut planned = PlannedEvidence::unread();
    planned.plan.reading = String::from("지금 전체 상태");
    ask_for_status(&mut planned.plan);
    Some(planned)
}

/// The general state needs the numbers of the resources, not a list with the first of them.
pub(super) fn only_counts(plan: &EvidencePlan, results: &mut [LookupResult]) {
    let is_whole = |l: &EvidenceLookup| *l == EvidenceLookup { source: String::from("resource"), ..l.place() };
    if !plan.lookups.iter().any(|l| l.source == SOURCE) || !plan.lookups.iter().any(is_whole) {
        return;
    }
    for r in results.iter_mut().filter(|r| r.source == "resource") {
        let is_entry = |line: &str| line.trim_start().split_once(". ").is_some_and(|(n, _)| n.parse::<u32>().is_ok());
        r.lines.retain(|line| !is_entry(line));
        r.listed = r.total.and_then(|t| usize::try_from(t).ok()).unwrap_or(r.listed);
    }
}

/// How many kinds of alerts are named as what to look at first.
const LOOK_FIRST: usize = 4;

/// Open critical alerts by kind, in the order in which a person should look at them: what is new and
/// about something that still exists, then what is new, then the rest. The same alerts as on the dashboard.
fn look_first(urgent: &Value, now: i64) -> Vec<String> {
    struct Kind<'a> {
        id: &'a str,
        new_here: usize,
        new: usize,
        gone: usize,
        alerts: Vec<&'a Value>,
    }
    if urgent["measurement_status"] != "measured" {
        return Vec::new();
    }
    let field = |alert: &'_ Value, name: &str| alert[name].as_str().unwrap_or("").to_string();
    let is_new = |alert: &Value| {
        let first = field(alert, "first_detected_at");
        let first = if first.is_empty() { field(alert, "detected_at") } else { first };
        fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&first).is_some_and(|at| now - at < 86_400)
    };
    let mut kinds: Vec<Kind<'_>> = Vec::new();
    for alert in urgent["alerts"].as_array().into_iter().flatten() {
        let id = alert["category"].as_str().unwrap_or("");
        let at = kinds.iter().position(|k| k.id == id).unwrap_or_else(|| {
            kinds.push(Kind { id, new_here: 0, new: 0, gone: 0, alerts: Vec::new() });
            kinds.len() - 1
        });
        let (kind, new, gone) = (&mut kinds[at], is_new(alert), alert["target_deleted"] == true);
        kind.new += usize::from(new);
        kind.new_here += usize::from(new && !gone);
        kind.gone += usize::from(gone);
        kind.alerts.push(alert);
    }
    if kinds.is_empty() {
        return vec![String::from("No critical alert is open that waits for a person.")];
    }
    kinds.sort_by_key(|k| std::cmp::Reverse((k.new_here, k.new, k.alerts.len())));
    let more = if urgent["more"] == true { "at least " } else { "" };
    // No total here: the complete count of alerts also holds those of open incidents, and two totals
    // that differ by a few only raise a question.
    let mut lines = vec![String::from(
        "LOOK FIRST at these kinds of open critical alerts, in this order. Alerts of an open incident are left out, because the incident stands for them. Name at least the first two with what happened, on what and when, and what to check. Say when one person or test groups explain most of them, but never call them harmless for that:"
    )];
    for (at, kind) in kinds.iter().take(LOOK_FIRST).enumerate() {
        let newest = kind.alerts.iter().max_by_key(|a| (is_new(a) && a["target_deleted"] != true, field(a, "detected_at"))).copied().unwrap_or(&Value::Null);
        let mut line = format!(
            "{}. {} | {more}{} open, {} of them first seen in the last 24 hours | the newest: {} at {} | {}",
            at + 1,
            question_labels::alert_category_names(kind.id).0,
            kind.alerts.len(),
            kind.new,
            short_target(&field(newest, "resource")),
            format_iso_utc_to_kst(&field(newest, "detected_at")),
            field(newest, "observation").chars().take(220).collect::<String>(),
        );
        if kind.gone > 0 {
            line.push_str(&format!(" | the resource of {} of them was deleted since", kind.gone));
        }
        lines.push(line);
    }
    lines
}

/// The connection to Azure, the required monitoring and the addresses outside.
pub(super) async fn record(state: &AppState, auth: &SafeAuthHeaders, lookup: &EvidenceLookup, english: bool) -> LookupResult {
    let (lines, mut urgent) = tokio::join!(
        crate::domains::settings::state_for_chat(state, auth.authorization.as_deref(), english),
        crate::repos::operations::fetch_urgent_alerts(&state.db)
    );
    let now = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&now_utc_iso()).unwrap_or(0);
    if let Some(alerts) = urgent["alerts"].as_array_mut().filter(|_| lookup.has_place()) {
        alerts.retain(|alert| is_in_place(lookup, alert["resource"].as_str().unwrap_or("")));
    }
    let first = look_first(&urgent, now);
    LookupResult {
        source: String::from(SOURCE),
        what: String::from("the connection to Azure, the required monitoring and the addresses outside, right now"),
        total: Some(i64::try_from(lines.len()).unwrap_or(0)),
        listed: lines.len(),
        lines: std::iter::once(String::from(
            "For a question about the general state, begin with what needs attention, or say that nothing does. Then give the number of resources, the open alerts (how many are new in the last 24 hours and how many are left from before) and incidents, the required monitoring and the connection, each with its number. A part that is unknown here is no problem by itself: say what is not known yet.",
        ))
        .chain(first)
        .chain(lines.into_iter().map(|line| format!("- {line}")))
        .collect(),
        counted_at: now_utc_iso(),
        ..LookupResult::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(sources: &[&str]) -> EvidencePlan {
        let lookups = sources.iter().map(|s| EvidenceLookup { source: s.to_string(), ..EvidenceLookup::default() }).collect();
        EvidencePlan { intent: String::from("answer"), lookups, ..EvidencePlan::default() }
    }

    fn sources(plan: &EvidencePlan) -> Vec<&str> {
        plan.lookups.iter().map(|l| l.source.as_str()).collect()
    }

    #[test]
    fn only_a_question_of_general_words_gets_the_state_without_a_model() {
        for asked in ["지금 상태 알려줘", "현재 상태는?", "문제 있어?", "what is the status now?", "Is everything ok?"] {
            let planned = plan_without_model(asked).expect(asked);
            assert_eq!(sources(&planned.plan), ["status"]);
        }
        for asked in ["비용 상태 알려줘", "지금 몇 시야?", "vm-a 상태 알려줘", "Is Redis healthy?", "안녕"] {
            assert!(plan_without_model(asked).is_none(), "{asked}");
        }
    }

    #[test]
    fn the_general_state_counts_the_resources_and_lists_none() {
        let mut asked = plan(&["status"]);
        add_parts(&mut asked);
        let read = LookupResult {
            source: String::from("resource"),
            total: Some(65),
            listed: 2,
            lines: ["Complete count by type and state: compute.vm [running] 65", "1. vm-a", "2. vm-b"].map(String::from).to_vec(),
            ..LookupResult::default()
        };
        let mut results = vec![read.clone()];
        only_counts(&asked, &mut results);
        assert_eq!((results[0].lines.len(), results[0].is_complete()), (1, true));
        let mut listed = vec![read];
        only_counts(&plan(&["resource"]), &mut listed);
        assert_eq!(listed[0].lines.len(), 3);
    }

    #[test]
    fn new_alerts_about_what_still_exists_come_first() {
        let alert = |kind: &str, first: &str, last: &str, name: &str, gone: bool| {
            json!({"category": kind, "first_detected_at": first, "detected_at": last, "resource": format!("scope-1/resource-group/rg-x/providers/a/b/{name}"),
                "observation": "something happened", "target_deleted": gone})
        };
        let urgent = json!({"measurement_status": "measured", "more": false, "alerts": [
            alert("old_kind", "2026-12-01T00:00:00Z", "2026-12-30T00:00:00Z", "o1", false),
            alert("old_kind", "", "2026-12-02T00:00:00Z", "o2", false),
            alert("gone_kind", "", "2026-12-30T00:30:00Z", "g1", true),
            alert("gone_kind", "", "2026-12-30T00:20:00Z", "g2", true),
            alert("new_kind", "", "2026-12-30T00:10:00Z", "n1", false),
        ]});
        let now = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs("2026-12-30T01:00:00Z").expect("time");
        let lines = look_first(&urgent, now);
        assert!(lines[0].contains("Alerts of an open incident are left out") && !lines[0].contains("5 open"), "{lines:?}");
        assert!(lines[1].starts_with("1. new_kind | 1 open, 1 of them") && lines[1].contains("n1 (rg-x)"), "{lines:?}");
        assert!(lines[2].starts_with("2. gone_kind") && lines[2].ends_with("the resource of 2 of them was deleted since"), "{lines:?}");
        assert!(lines[3].starts_with("3. old_kind | 2 open, 0 of them"), "{lines:?}");
        assert_eq!(look_first(&json!({"measurement_status": "measured", "alerts": []}), now).len(), 1);
        assert!(look_first(&json!({"measurement_status": "not-measured", "alerts": []}), now).is_empty(), "nothing is claimed that was not read");
    }

    #[test]
    fn a_screen_that_did_not_come_with_the_question_is_not_read() {
        let mut asked = plan(&["screen", "alert"]);
        without_missing_screen(&mut asked, "Alerts: 3");
        assert_eq!(sources(&asked), ["screen", "alert"]);
        without_missing_screen(&mut asked, "");
        assert_eq!(sources(&asked), ["alert"]);
    }

    #[test]
    fn the_general_state_brings_its_counts_and_other_questions_do_not() {
        let mut asked = plan(&[]);
        ask_for_status(&mut asked);
        add_parts(&mut asked);
        assert_eq!(sources(&asked), ["status", "alert", "incident", "resource"]);
        assert_eq!(asked.lookups[1].states, ["open"]);
        let mut other = plan(&["cost"]);
        add_parts(&mut other);
        assert_eq!(sources(&other), ["cost"]);
    }
}
