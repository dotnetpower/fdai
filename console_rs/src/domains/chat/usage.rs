// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `GET /api/v1/chat/usage`: the own conversations of the last days with their tokens, their estimated cost
//! and a score that says whether the question was settled.
//!
//! The score follows from what was recorded, and no model is asked for it. The same records give the same
//! score, and each score names its reason.

use super::*;
use crate::repos::chat::usage::{self as records, AskedQuestion, Used};
use std::collections::BTreeMap;

/// A conversation with this score or less needs a second look.
const LOW: u8 = 3;

/// Two questions with the same words, whatever stands between the words.
fn is_same_question(a: &str, b: &str) -> bool {
    let words = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (a, b) = (words(a), words(b));
    !a.is_empty() && a == b
}

/// How one question ended, from 1 to 5. `next` is the question after it in the same conversation.
fn score_of(question: &AskedQuestion, next: Option<&AskedQuestion>) -> (u8, &'static str) {
    if question.down > 0 && question.down >= question.up {
        (1, "voted_down")
    } else if !question.is_answered {
        (1, "not_answered")
    } else if question.up > 0 {
        (5, "voted_up")
    } else if next.is_some_and(|next| is_same_question(&question.text, &next.text)) {
        (2, "asked_again")
    } else if question.is_replaced {
        (3, "records_only")
    } else if question.is_empty {
        (3, "no_record")
    } else if question.is_checked {
        (4, "checked")
    } else {
        (3, "not_checked")
    }
}

/// The last question decides, because earlier ones can be steps on the way. One that went wrong keeps the
/// conversation at the middle, so that it is still looked at. A check asks the same on purpose.
fn conversation_score(asked: &[&AskedQuestion], is_repeated: bool) -> (u8, &'static str) {
    let scores: Vec<_> = asked.iter().enumerate().map(|(at, q)| score_of(q, asked.get(at + 1).copied().filter(|_| !is_repeated))).collect();
    let last = scores.last().copied().unwrap_or((LOW, "not_checked"));
    let worst = scores.iter().copied().min_by_key(|(score, _)| *score).unwrap_or(last);
    if last.0 > LOW && worst.0 < LOW { (LOW, worst.1) } else { last }
}

fn shown(used: &Used) -> Value {
    json!({
        "calls": used.calls, "input_tokens": used.input, "output_tokens": used.output,
        // A conversation whose prices are all unknown has an unknown cost, which is not a cost of zero.
        "cost_usd": (used.calls > used.unpriced || used.calls == 0).then_some(used.cost_usd), "unpriced_calls": used.unpriced,
    })
}

/// The newest conversation first, and the totals by who started it.
fn answer(asked: &[AskedQuestion], used: &BTreeMap<String, Used>) -> Value {
    let mut sessions: BTreeMap<&str, Vec<&AskedQuestion>> = BTreeMap::new();
    for question in asked {
        sessions.entry(&question.session).or_default().push(question);
    }
    let mut totals: BTreeMap<&str, (usize, usize, Used)> = BTreeMap::new();
    let mut rows: Vec<Value> = Vec::new();
    for (session, asked) in &sessions {
        let origin = records::origin_of(session);
        let of_this = used.get(*session).copied().unwrap_or_default();
        let total = totals.entry(origin).or_default();
        total.0 += 1;
        total.1 += asked.len();
        total.2.add(&of_this);
        let (score, reason) = conversation_score(asked, origin == "check");
        let last = asked.last().expect("a conversation has a question");
        rows.push(json!({
            "session_id": session, "origin": origin, "title": last.title, "first_question": asked[0].text, "last_question": last.text,
            "questions": asked.len(), "last_at": last.asked_at, "score": score, "reason": reason, "used": shown(&of_this),
        }));
    }
    rows.sort_by(|a, b| b["last_at"].as_str().cmp(&a["last_at"].as_str()));
    let totals: Vec<Value> = ["person", "check", "investigation"]
        .into_iter()
        .filter_map(|origin| totals.get(origin).map(|(conversations, questions, used)| json!({ "origin": origin, "conversations": conversations, "questions": questions, "used": shown(used) })))
        .collect();
    json!({ "days": records::DAYS, "low": LOW, "totals": totals, "items": rows })
}

pub(super) async fn api_usage(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let refused = |code: &str| secure_json_response(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": code }));
    if !state.db.is_configured() {
        return refused("postgres_unconfigured");
    }
    let viewer = private_data_viewer(&state, &headers).await;
    match tokio::join!(records::questions(&state.db, &viewer), records::used(&state.db, &viewer)) {
        (Ok(asked), Ok(used)) => secure_json_response(StatusCode::OK, answer(&asked, &used)),
        _ => refused("usage_not_readable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(session: &str, text: &str) -> AskedQuestion {
        AskedQuestion { session: session.into(), text: text.into(), asked_at: String::from("2027-01-01T00:00:00Z"), is_answered: true, is_checked: true, ..AskedQuestion::default() }
    }

    #[test]
    fn a_score_follows_from_the_records_and_says_why() {
        let good = asked("s", "디스크 사용량?");
        assert_eq!(score_of(&good, None), (4, "checked"));
        assert_eq!(score_of(&good, Some(&asked("s", "디스크  사용량"))), (2, "asked_again"));
        assert_eq!(score_of(&good, Some(&asked("s", "네트워크 사용량"))), (4, "checked"));
        assert_eq!(score_of(&AskedQuestion { up: 1, is_checked: false, ..good.clone() }, None), (5, "voted_up"));
        assert_eq!(score_of(&AskedQuestion { up: 1, down: 1, ..good.clone() }, None), (1, "voted_down"));
        assert_eq!(score_of(&AskedQuestion { is_answered: false, ..good.clone() }, None), (1, "not_answered"));
        assert_eq!(score_of(&AskedQuestion { is_replaced: true, ..good.clone() }, None), (3, "records_only"));
        assert_eq!(score_of(&AskedQuestion { is_empty: true, ..good.clone() }, None), (3, "no_record"));
        assert_eq!(score_of(&AskedQuestion { is_checked: false, ..good }, None), (3, "not_checked"));
    }

    #[test]
    fn the_last_question_decides_and_an_earlier_failure_stays_visible() {
        let (good, bad) = (asked("s", "a"), AskedQuestion { is_answered: false, ..asked("s", "b") });
        assert_eq!(conversation_score(&[&bad, &good], false), (3, "not_answered"));
        assert_eq!(conversation_score(&[&good, &bad], false), (1, "not_answered"));
        assert_eq!(conversation_score(&[&good, &good], false), (3, "asked_again"));
        assert_eq!(conversation_score(&[&good, &good], true), (4, "checked"), "a check repeats its question on purpose");
    }

    #[test]
    fn totals_are_apart_by_who_started_and_an_unknown_price_is_not_zero() {
        let used = BTreeMap::from([
            (String::from("s"), Used { calls: 2, input: 10, output: 5, cost_usd: 0.5, unpriced: 1 }),
            (String::from("check-1"), Used { calls: 1, input: 1, output: 1, cost_usd: 0.0, unpriced: 1 }),
        ]);
        let found = answer(&[asked("s", "a"), asked("check-1", "b"), asked("check-1", "b")], &used);
        assert_eq!(found["totals"][0]["origin"], "person");
        assert_eq!(found["totals"][1]["questions"], 2);
        assert_eq!(found["totals"][0]["used"]["cost_usd"], 0.5);
        assert!(found["totals"][1]["used"]["cost_usd"].is_null());
        assert_eq!(found["items"].as_array().map(Vec::len), Some(2));
    }
}
