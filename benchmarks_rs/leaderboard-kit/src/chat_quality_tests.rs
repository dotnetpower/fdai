// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn corpus() -> Corpus {
    parse_corpus(include_str!("../../../eval/chat-quality/cases.v1.json")).expect("the case file is valid")
}

/// Values that look like the real ones but belong to nothing.
fn facts(corpus: &Corpus) -> Facts {
    let mut facts = Facts::new();
    for name in corpus.facts.keys() {
        facts.insert(name.clone(), BTreeMap::new());
    }
    let counts: BTreeSet<(&str, &str)> = corpus
        .cases
        .iter()
        .flat_map(|c| c.answer.numbers.iter().chain(c.counted.iter().map(|n| &n.total)))
        .flat_map(|text| placeholders(text))
        .collect();
    let mut next = 40;
    for (fact, column) in corpus.cases.iter().flat_map(Case::texts).flat_map(placeholders) {
        let row = facts.get_mut(fact).expect("known fact");
        row.entry(column.to_string()).or_insert_with(|| {
            next += 7;
            match column {
                "total" if fact == "month_cost" => String::from("1234.56"),
                _ if counts.contains(&(fact, column)) => next.to_string(),
                "port" => next.to_string(),
                "number" => format!("INC-{next}"),
                _ => format!("{}-{column}-{next}", fact.replace('_', "-")),
            }
        });
    }
    facts
}

/// The run in which every question got the answer that `answer` gives.
fn run_with(corpus: &Corpus, answer: impl Fn(&Case) -> String) -> Run {
    let facts = facts(corpus);
    let reply = |case: &Case| {
        let total = case.counted.as_ref().and_then(|c| fill(&c.total, &facts)).and_then(|t| t.parse::<i64>().ok());
        let read: Vec<Value> =
            case.plan.sources.iter().map(|s| json!({"source": s, "total": total})).collect();
        Reply {
            request_id: case.id.clone(),
            answer: fill(&answer(case), &facts).expect("every value is known"),
            first_text_ms: Some(1000),
            total_ms: 1500,
            record: Some(json!({"intent": case.plan.intent, "read": read, "elapsed_ms": 1490,
                "measured": {"first_text_ms": 990, "rewrites": 0}})),
            ..Reply::default()
        }
    };
    Run {
        release: String::from("test"),
        corpus_version: corpus.corpus_version.clone(),
        replies: corpus.cases.iter().map(|c| (c.id.clone(), reply(c))).collect(),
        facts_before: facts.clone(),
        facts_after: facts,
    }
}

#[test]
fn every_right_answer_passes_and_the_grades_do_not_change() {
    let corpus = corpus();
    let run = run_with(&corpus, |c| c.right.clone());
    let first = report(&corpus, &run).expect("report");
    let all = corpus.cases.len();
    assert_eq!(first["correct"], all, "{:#}", first["cases"]);
    assert_eq!(first["first_text_client_minus_stored_ms"], json!({"compared": all, "largest": 10}));
    let saved: Run = serde_json::from_str(&serde_json::to_string(&run).expect("saved")).expect("read again");
    assert_eq!(first, report(&corpus, &saved).expect("second report"));
}

#[test]
fn every_wrong_answer_fails() {
    let corpus = corpus();
    let most = corpus.cases.iter().map(|c| c.wrong.len()).max().unwrap_or(0);
    for turn in 0..most {
        let run = run_with(&corpus, |c| c.wrong[turn % c.wrong.len()].clone());
        for case in &corpus.cases {
            let grade = grade_case(case, &run);
            assert_eq!(grade.verdict, Verdict::Wrong, "{} passed: {}", case.id, case.wrong[turn % case.wrong.len()]);
        }
    }
    let empty = run_with(&corpus, |_| String::new());
    assert!(corpus.cases.iter().all(|c| grade_case(c, &empty).verdict == Verdict::Wrong));
}

#[test]
fn a_question_without_an_answer_or_a_known_value_is_not_measured() {
    let corpus = corpus();
    let case = corpus.cases.iter().find(|c| c.counted.is_some() && !c.facts().is_empty()).expect("a counted case");
    let good = run_with(&corpus, |c| c.right.clone());
    let check = |change: &dyn Fn(&mut Run), owner: Owner| {
        let mut run = good.clone();
        change(&mut run);
        let grade = grade_case(case, &run);
        assert_eq!((grade.verdict, grade.owner), (Verdict::NotMeasured, Some(owner)), "{:?}", grade.reasons);
    };
    let fact = case.facts().into_iter().next().expect("a fact").to_string();
    check(&|r| drop(r.replies.remove(&case.id)), Owner::Service);
    check(&|r| r.replies.get_mut(&case.id).unwrap().failure = Some(String::from("HTTP 429")), Owner::Service);
    check(&|r| r.replies.get_mut(&case.id).unwrap().record = None, Owner::Service);
    for measured in [json!({"planned_by": "names"}), json!({"planned_by": "none"}), json!({"planned_by": "model", "models": {"answer": "console-v1-records"}})] {
        check(&|r| r.replies.get_mut(&case.id).unwrap().record.as_mut().unwrap()["measured"] = measured.clone(), Owner::Service);
    }
    check(&|r| drop(r.facts_before.remove(&fact)), Owner::Collector);
    // The environment changed during the run, so nobody knows which value the answer had to show.
    check(&|r| drop(r.facts_after.get_mut(&fact).unwrap().insert(String::from("total"), String::from("1"))), Owner::Collector);
}

#[test]
fn a_wrong_answer_names_the_part_that_failed() {
    let corpus = corpus();
    let case = corpus.cases.iter().find(|c| c.counted.is_some() && !c.answer.numbers.is_empty()).expect("a counted case");
    let owner = |answer: &str, record: Value| {
        let mut run = run_with(&corpus, |_| answer.to_string());
        run.replies.get_mut(&case.id).unwrap().record = Some(record);
        let grade = grade_case(case, &run);
        (grade.verdict, grade.owner)
    };
    let read = |total: Value| json!({"intent": "answer", "read": [{"source": case.plan.sources[0], "total": total}]});
    let right: i64 = fill(&case.counted.as_ref().unwrap().total, &facts(&corpus)).unwrap().parse().unwrap();
    assert_eq!(owner(&case.right, json!({"intent": "answer", "read": []})), (Verdict::Wrong, Some(Owner::Planner)));
    assert_eq!(owner(&case.wrong[0], read(json!(right + 1))), (Verdict::Wrong, Some(Owner::EvidenceReader)));
    assert_eq!(owner(&case.wrong[0], read(json!(right))), (Verdict::Wrong, Some(Owner::Answer)));
}

#[test]
fn only_a_number_of_its_own_counts() {
    assert!(has_number("VM은 **15대**입니다.", "15"));
    assert!(has_number("| VM | 1,495 |", "1495"));
    assert!(has_number("비용은 5,062.25 USD입니다.", "5062.25"));
    assert!(has_number("비용은 약 5,062 USD입니다.", "5062.25"));
    for text in ["15. vm-a", "vm-15는", "2026년 12월 15일", "15:00 기준", "2026-12-15", "150대", "1.15 GiB", "INC-15"] {
        assert!(!has_number(text, "15"), "{text}");
    }
}

#[test]
fn the_stream_gives_the_time_of_the_first_text_and_the_last_answer() {
    let mut reply = Reply::default();
    assert!(!read_event("event: meta\ndata: {\"request_id\":\"req-1\"}\n\n", 5, &mut reply));
    assert!(!read_event("event: delta\ndata: {\"text\":\" \"}\n\n", 50, &mut reply));
    assert!(!read_event("event: delta\ndata: {\"text\":\"a\"}\n\n", 60, &mut reply));
    assert!(!read_event("event: delta\ndata: {\"text\":\"b\"}\n\n", 70, &mut reply));
    assert!(read_event("event: done\ndata: {\"answer\":\"ab\"}\n\n", 90, &mut reply));
    assert_eq!((reply.request_id.as_str(), reply.answer.as_str()), ("req-1", "ab"));
    assert_eq!((reply.first_text_ms, reply.total_ms), (Some(60), 90));
}

#[test]
fn a_question_to_an_agent_is_sent_as_the_composer_sends_it() {
    let corpus = corpus();
    let of = |category: &str| corpus.cases.iter().find(|c| c.category == category).expect("a case of the category");
    let several = request_body(of("agent_several"), "q", "s");
    assert_eq!(several["asked_agents"], json!(["Thor", "Var", "Saga", "Odin"]));
    assert_eq!(request_body(of("agent_discussion"), "q", "s")["mode"], "discussion");
    let plain = request_body(of("agent_without_field"), "q", "s");
    assert!(plain.get("asked_agents").is_none() && plain.get("mode").is_none(), "{plain}");
}

#[test]
fn the_number_review_is_held_against_the_grades() {
    let corpus = corpus();
    let mut run = run_with(&corpus, |c| c.right.clone());
    let counted: Vec<String> = corpus.cases.iter().filter(|c| !c.answer.numbers.is_empty()).map(|c| c.id.clone()).take(4).collect();
    let review = |findings: Value| Some(json!({"read": true, "result": {"fits": 2, "not_read": 1, "findings": findings}}));
    let doubt = json!([{"mark": 1, "number": "7", "misfits": ["whose"], "lines": []}]);
    let mut set = |i: usize, wrong: bool, found: Option<Value>| {
        let reply = run.replies.get_mut(&counted[i]).expect("asked");
        reply.number_review = found;
        if wrong {
            reply.answer = String::from("-");
        }
    };
    set(0, false, review(doubt.clone()));
    set(1, true, review(doubt));
    set(2, true, review(json!([])));
    set(3, false, Some(json!({"read": false, "reason": "busy", "result": null})));
    let seen = &report(&corpus, &run).expect("report")["number_review"];
    assert_eq!(seen["doubted_in_correct_answers"][0]["id"], counted[0].as_str());
    assert_eq!(seen["doubted_in_wrong_answers"][0]["id"], counted[1].as_str());
    assert_eq!(seen["wrong_answers_without_doubt"], json!([counted[2]]));
    assert_eq!((&seen["answers_read"], &seen["answers_not_read"], &seen["numbers_fit"]), (&json!(3), &json!(1), &json!(6)));
}
