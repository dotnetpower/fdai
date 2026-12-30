// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Asks the Console chat a fixed set of questions and grades the answers against the records.
//!
//! The expected values are read from the database when the run starts, with queries of their own, so
//! the cases hold no name of a real resource and stay right when the environment changes. Grading
//! uses only the saved run, so the same run always gets the same grades.

use fdai_adapter_postgres::{pg_quote_literal, PgWireClient, PgConnectionConfig};
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ASK_AT_ONCE: usize = 3;
/// The number review runs after the answer, and a doubted answer is read twice. The doubted ones come last,
/// so a short wait would leave out just these. The wait ends when no new review came for this long.
const REVIEW_QUIET: Duration = Duration::from_secs(45);
const REVIEW_WAIT: Duration = Duration::from_secs(600);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corpus {
    pub schema_version: String,
    pub corpus_version: String,
    /// One query per fact. It returns one row, and `{fact.column}` stands for a value of it.
    pub facts: BTreeMap<String, String>,
    pub cases: Vec<Case>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub category: String,
    pub ask: String,
    pub language: String,
    /// The case whose conversation this question continues.
    #[serde(default)]
    pub after: Option<String>,
    /// The agents that the composer sends for the `@` names in the question.
    #[serde(default)]
    pub asked_agents: Vec<String>,
    /// How the composer asks: a plain question without it, or `discussion`.
    #[serde(default)]
    pub mode: Option<String>,
    /// Facts that must hold although the texts show no value of them.
    #[serde(default)]
    pub needs: Vec<String>,
    pub plan: ExpectedPlan,
    /// What the lookup of the records must have counted. It only tells whose mistake a wrong answer is.
    #[serde(default)]
    pub counted: Option<ExpectedCount>,
    pub answer: ExpectedAnswer,
    /// An answer that must pass and answers that must fail, so that a check that lets everything
    /// through is found without a model.
    pub right: String,
    pub wrong: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedPlan {
    pub intent: String,
    /// Another reading of the question that is just as right.
    #[serde(default)]
    pub or_intent: Option<String>,
    /// One of these must have been read. Empty when the question needs no records.
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedCount {
    pub source: String,
    pub total: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedAnswer {
    /// Every one of these texts is in the answer.
    #[serde(default)]
    pub all: Vec<String>,
    /// At least one text of every group is in the answer.
    #[serde(default)]
    pub any: Vec<Vec<String>>,
    /// None of these texts is in the answer.
    #[serde(default)]
    pub none: Vec<String>,
    /// Every one of these numbers stands in the answer as a number of its own.
    #[serde(default)]
    pub numbers: Vec<String>,
}

/// What one question brought back. It can hold real names, so a run file is never committed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reply {
    /// Why there is no answer to grade: not asked, HTTP error, time-out.
    pub failure: Option<String>,
    pub request_id: String,
    pub answer: String,
    pub first_text_ms: Option<u64>,
    pub total_ms: u64,
    /// The record that the Console stored for the question.
    pub record: Option<Value>,
    /// What the number review of the Console found, when it is turned on.
    #[serde(default)]
    pub number_review: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Run {
    pub release: String,
    pub corpus_version: String,
    pub facts_before: BTreeMap<String, BTreeMap<String, String>>,
    pub facts_after: BTreeMap<String, BTreeMap<String, String>>,
    pub replies: BTreeMap<String, Reply>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Correct,
    Wrong,
    NotMeasured,
}

/// Which part has to be repaired.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Planner,
    EvidenceReader,
    Answer,
    Collector,
    Service,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Grade {
    pub id: String,
    pub category: String,
    pub verdict: Verdict,
    pub owner: Option<Owner>,
    /// Written with the placeholders of the case, so a report shows no name of a real resource.
    pub reasons: Vec<String>,
}

pub fn parse_corpus(raw: &str) -> Result<Corpus, String> {
    let corpus: Corpus = serde_json::from_str(raw).map_err(|e| format!("the case file can't be read: {e}"))?;
    let mut seen = BTreeSet::new();
    for case in &corpus.cases {
        if !seen.insert(case.id.as_str()) {
            return Err(format!("{}: the id is used twice", case.id));
        }
        if let Some(first) = case.after.as_deref() {
            let known = corpus.cases.iter().any(|c| c.id == first && c.after.is_none());
            if !known {
                return Err(format!("{}: it must follow a question that opens a conversation", case.id));
            }
        }
        if !matches!(case.language.as_str(), "ko" | "en") {
            return Err(format!("{}: unknown language", case.id));
        }
        if case.wrong.is_empty() {
            return Err(format!("{}: it has no wrong answer to test the check with", case.id));
        }
        if let Some(fact) = case.facts().into_iter().find(|f| !corpus.facts.contains_key(*f)) {
            return Err(format!("{}: there is no fact `{fact}`", case.id));
        }
    }
    Ok(corpus)
}

impl Case {
    fn texts(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.ask)
            .chain([&self.right])
            .chain(&self.wrong)
            .chain(self.counted.iter().map(|c| &c.total))
            .chain(&self.answer.all)
            .chain(self.answer.any.iter().flatten())
            .chain(&self.answer.none)
            .chain(&self.answer.numbers)
            .map(String::as_str)
    }

    fn facts(&self) -> BTreeSet<&str> {
        self.texts().flat_map(placeholders).map(|(fact, _)| fact).chain(self.needs.iter().map(String::as_str)).collect()
    }
}

/// The `{fact.column}` marks of a text.
fn placeholders(text: &str) -> Vec<(&str, &str)> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}'))
        .filter_map(|(mark, _)| mark.split_once('.'))
        .collect()
}

type Facts = BTreeMap<String, BTreeMap<String, String>>;

/// The text with its values, or `None` when one of them is not known.
fn fill(text: &str, facts: &Facts) -> Option<String> {
    let mut out = text.to_string();
    for (fact, column) in placeholders(text) {
        let value = facts.get(fact)?.get(column).filter(|v| !v.is_empty())?;
        out = out.replace(&format!("{{{fact}.{column}}}"), value);
    }
    Some(out)
}

/// The numbers of a text that stand on their own: not a part of a name, a date, a time or the
/// position in a list.
fn own_numbers(text: &str) -> Vec<f64> {
    let mut found = Vec::new();
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut at = 0;
        while at < chars.len() {
            if !chars[at].is_ascii_digit() {
                at += 1;
                continue;
            }
            let start = at;
            while at < chars.len()
                && (chars[at].is_ascii_digit()
                    || (matches!(chars[at], ',' | '.') && chars.get(at + 1).is_some_and(char::is_ascii_digit)))
            {
                at += 1;
            }
            let joins = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | ':' | '.' | '#');
            let before = start.checked_sub(1).map(|i| chars[i]);
            let list_position =
                chars[..start].iter().all(|c| c.is_whitespace()) && matches!(chars.get(at), Some('.' | ')'));
            let inside_name = before.is_some_and(joins)
                || chars.get(at).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | ':'));
            let date = matches!(chars.get(at), Some('년' | '월' | '일' | '시' | '분' | '초'));
            if !list_position && !inside_name && !date {
                let digits: String = chars[start..at].iter().filter(|c| **c != ',').collect();
                found.extend(digits.parse::<f64>().ok());
            }
        }
    }
    found
}

fn has_number(answer: &str, expected: &str) -> bool {
    // An amount may be rounded to whole units. A count may not.
    let tolerance = if expected.contains('.') { 1.0 } else { 0.000_1 };
    expected.parse::<f64>().is_ok_and(|e| own_numbers(answer).iter().any(|n| (n - e).abs() < tolerance))
}

fn in_language(answer: &str, language: &str) -> bool {
    let hangul = answer.chars().filter(|c| ('가'..='힣').contains(c)).count();
    let latin = answer.chars().filter(char::is_ascii_alphabetic).count();
    match language {
        "en" => latin > 0 && hangul * 10 < latin,
        _ => hangul >= 5,
    }
}

/// What is wrong with the text of an answer. `None` when an expected value is not known.
fn answer_faults(case: &Case, answer: &str, facts: &Facts) -> Option<Vec<String>> {
    let low = answer.to_lowercase();
    let holds = |text: &String| fill(text, facts).map(|t| low.contains(&t.to_lowercase()));
    let mut faults = Vec::new();
    if answer.trim().is_empty() {
        faults.push(String::from("the answer is empty"));
    } else if !in_language(answer, &case.language) {
        faults.push(format!("the answer is not in {}", case.language));
    }
    for text in &case.answer.all {
        if !holds(text)? {
            faults.push(format!("`{text}` is missing"));
        }
    }
    for group in &case.answer.any {
        let mut one = false;
        for text in group {
            one |= holds(text)?;
        }
        if !one {
            faults.push(format!("none of `{}` is there", group.join("`, `")));
        }
    }
    for text in &case.answer.none {
        if holds(text)? {
            faults.push(format!("`{text}` must not be there"));
        }
    }
    for number in &case.answer.numbers {
        if !has_number(answer, &fill(number, facts)?) {
            faults.push(format!("the number `{number}` is missing"));
        }
    }
    Some(faults)
}

fn plan_faults(case: &Case, record: &Value) -> Vec<String> {
    let mut faults = Vec::new();
    let intent = record.get("intent").and_then(Value::as_str).unwrap_or("");
    if intent != case.plan.intent && Some(intent) != case.plan.or_intent.as_deref() {
        faults.push(format!("the question was understood as `{intent}`, not `{}`", case.plan.intent));
    }
    let read = read_sources(record);
    if !case.plan.sources.is_empty() && !case.plan.sources.iter().any(|s| read.iter().any(|(r, _)| r == s)) {
        let got: Vec<&str> = read.iter().map(|(s, _)| *s).collect();
        faults.push(format!("it read `{}`, and none of `{}`", got.join("`, `"), case.plan.sources.join("`, `")));
    }
    faults
}

/// Whether no model read the question or none wrote the answer, for example because it was busy. The
/// Console then shows its records, and that says nothing about the quality of an answer.
fn without_model(record: &Value) -> bool {
    let text = |path: &str| record.pointer(path).and_then(Value::as_str).unwrap_or("");
    matches!(text("/measured/planned_by"), "names" | "none") || text("/measured/models/answer") == "console-v1-records"
}

fn read_sources(record: &Value) -> Vec<(&str, Option<i64>)> {
    let read = record.get("read").and_then(Value::as_array);
    read.into_iter()
        .flatten()
        .map(|r| (r.get("source").and_then(Value::as_str).unwrap_or(""), r.get("total").and_then(Value::as_i64)))
        .collect()
}

pub fn grade_case(case: &Case, run: &Run) -> Grade {
    let grade = |verdict, owner, reasons| Grade {
        id: case.id.clone(),
        category: case.category.clone(),
        verdict,
        owner,
        reasons,
    };
    let unmeasured = |owner, reason: String| grade(Verdict::NotMeasured, Some(owner), vec![reason]);
    for fact in case.facts() {
        let before = run.facts_before.get(fact);
        if before.is_none() {
            return unmeasured(Owner::Collector, format!("the records hold no `{fact}` to compare with"));
        }
        if before != run.facts_after.get(fact) {
            return unmeasured(Owner::Collector, format!("`{fact}` changed while the questions were asked"));
        }
    }
    let Some(reply) = run.replies.get(&case.id) else {
        return unmeasured(Owner::Service, String::from("the question was not asked"));
    };
    if let Some(failure) = reply.failure.as_ref() {
        return unmeasured(Owner::Service, failure.clone());
    }
    let Some(record) = reply.record.as_ref() else {
        return unmeasured(Owner::Service, String::from("no record of the question was stored"));
    };
    if without_model(record) {
        return unmeasured(Owner::Service, String::from("no model answered"));
    }
    let Some(text) = answer_faults(case, &reply.answer, &run.facts_before) else {
        return unmeasured(Owner::Collector, String::from("an expected value is empty"));
    };
    let plan = plan_faults(case, record);
    // An answer about the environment without its records is a guess, also when the guess is right.
    if !plan.is_empty() {
        return grade(Verdict::Wrong, Some(Owner::Planner), [plan, text].concat());
    }
    if text.is_empty() {
        return grade(Verdict::Correct, None, Vec::new());
    }
    if let Some(expected) = case.counted.as_ref() {
        let total = fill(&expected.total, &run.facts_before).and_then(|t| t.parse::<i64>().ok());
        let counted = read_sources(record).iter().any(|(s, n)| *s == expected.source && *n == total);
        if !counted {
            let reason = format!("the lookup of `{}` did not count `{}`", expected.source, expected.total);
            return grade(Verdict::Wrong, Some(Owner::EvidenceReader), [vec![reason], text].concat());
        }
    }
    grade(Verdict::Wrong, Some(Owner::Answer), text)
}

fn percentile(mut values: Vec<u64>, percent: usize) -> Option<u64> {
    values.sort_unstable();
    let last = values.len().checked_sub(1)?;
    values.get((values.len() * percent / 100).min(last)).copied()
}

/// The result of a run without questions, answers or names, so it can be shown and compared.
pub fn report(corpus: &Corpus, run: &Run) -> Result<Value, String> {
    if corpus.corpus_version != run.corpus_version {
        return Err(format!(
            "the run used the cases of {}, but the case file is {}",
            run.corpus_version, corpus.corpus_version
        ));
    }
    let grades: Vec<Grade> = corpus.cases.iter().map(|c| grade_case(c, run)).collect();
    let count = |v: Verdict| grades.iter().filter(|g| g.verdict == v).count();
    let mut owners: BTreeMap<String, usize> = BTreeMap::new();
    for owner in grades.iter().filter(|g| g.verdict == Verdict::Wrong).filter_map(|g| g.owner) {
        let name = serde_json::to_value(owner).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        *owners.entry(name).or_default() += 1;
    }
    let answered: Vec<&Reply> = run.replies.values().filter(|r| r.failure.is_none()).collect();
    let stored = |r: &Reply, path: &str| r.record.as_ref().and_then(|v| v.pointer(path)).cloned();
    let stored_ms = |path: &str| -> Vec<u64> {
        answered.iter().filter_map(|r| stored(r, path)).filter_map(|v| v.as_u64()).collect()
    };
    let spread = |v: Vec<u64>| json!({"measured": v.len(), "p50": percentile(v.clone(), 50), "p95": percentile(v, 95)});
    let distinct = |path: &str| -> BTreeSet<String> {
        answered.iter().filter_map(|r| stored(r, path)).filter_map(|v| v.as_str().map(String::from)).collect()
    };
    // The client can see a text only after the Console sent it, so a large gap means a wrong clock start.
    let gaps: Vec<u64> = answered
        .iter()
        .filter_map(|r| Some(r.first_text_ms?.abs_diff(stored(r, "/measured/first_text_ms")?.as_u64()?)))
        .collect();
    Ok(json!({
        "release": run.release,
        "corpus_version": run.corpus_version,
        "models": {"plan": distinct("/measured/models/plan"), "answer": distinct("/measured/models/answer")},
        "prompt_versions": {
            "plan": distinct("/measured/prompt_versions/plan"),
            "answer": distinct("/measured/prompt_versions/answer"),
            "records": distinct("/measured/prompt_versions/records"),
        },
        "seed": Value::Null,
        "correct": count(Verdict::Correct),
        "wrong": count(Verdict::Wrong),
        "not_measured": count(Verdict::NotMeasured),
        "wrong_by_owner": owners,
        "client_ms": {
            "first_text": spread(answered.iter().filter_map(|r| r.first_text_ms).collect()),
            "total": spread(answered.iter().map(|r| r.total_ms).collect()),
        },
        "stored_ms": {
            "first_text": spread(stored_ms("/measured/first_text_ms")),
            "plan": spread(stored_ms("/measured/plan_ms")),
            "read": spread(stored_ms("/measured/read_ms")),
            "generation": spread(stored_ms("/measured/generation_ms")),
            "total": spread(stored_ms("/elapsed_ms")),
        },
        "first_text_client_minus_stored_ms": {"compared": gaps.len(), "largest": gaps.iter().max()},
        "written_again": stored_ms("/measured/rewrites").iter().filter(|n| **n > 0).count(),
        "number_review": reviewed_numbers(&grades, run),
        "cases": grades,
    }))
}

/// Holds the number review against the grades. A number that it doubts in a correct answer is probably a
/// false alarm. A wrong answer where it doubts nothing is one that it missed, unless a number was not at
/// fault. Only the ids of the cases are named, so a person can look at the answers in the run file.
fn reviewed_numbers(grades: &[Grade], run: &Run) -> Value {
    let (mut read, mut not_read, mut fits, mut unread_numbers) = (0, 0, 0, 0);
    let mut doubted = [Vec::new(), Vec::new()];
    let mut missed: Vec<&str> = Vec::new();
    for grade in grades.iter().filter(|g| g.verdict != Verdict::NotMeasured) {
        let Some(review) = run.replies.get(&grade.id).and_then(|r| r.number_review.as_ref()) else { continue };
        let Some(findings) = review.pointer("/result/findings").and_then(Value::as_array) else {
            not_read += 1;
            continue;
        };
        read += 1;
        let number = |path: &str| review.pointer(path).and_then(Value::as_u64).unwrap_or(0);
        fits += number("/result/fits");
        unread_numbers += number("/result/not_read");
        let wrong = grade.verdict == Verdict::Wrong;
        if wrong && findings.is_empty() {
            missed.push(&grade.id);
        }
        for finding in findings {
            doubted[usize::from(wrong)].push(json!({"id": grade.id, "mark": finding["mark"], "misfits": finding["misfits"]}));
        }
    }
    let [in_correct, in_wrong] = doubted;
    json!({
        "answers_read": read, "answers_not_read": not_read,
        "numbers_fit": fits, "numbers_not_read": unread_numbers,
        "doubted_in_correct_answers": in_correct, "doubted_in_wrong_answers": in_wrong,
        "wrong_answers_without_doubt": missed,
    })
}

async fn stored_json(cfg: &PgConnectionConfig, key: &str) -> Result<Option<Value>, String> {
    // fdai-ignore: fdai.rust.sql-format-string reason=the key is a quoted literal
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key));
    let read = PgWireClient::query_many_readonly_pooled(cfg, &[&sql]).await?;
    let cell = read.first().and_then(|r| r.rows.first()).and_then(|r| r.first()).cloned().flatten();
    Ok(cell.and_then(|raw| serde_json::from_str(&raw).ok()))
}

/// Reads each fact with its own query. A fact without exactly one row is left out, which makes its
/// cases "not measured" instead of right or wrong.
async fn read_facts(cfg: &PgConnectionConfig, corpus: &Corpus) -> Facts {
    let mut facts = Facts::new();
    for (name, sql) in &corpus.facts {
        match PgWireClient::query_many_readonly_pooled(cfg, &[sql]).await {
            Ok(read) => {
                if let Some([row]) = read.first().map(|r| r.rows.as_slice()) {
                    let cells = row.iter().map(|c| c.clone().unwrap_or_default());
                    facts.insert(name.clone(), read[0].columns.iter().cloned().zip(cells).collect());
                }
            }
            Err(e) => eprintln!("fact {name} can't be read: {e}"),
        }
    }
    facts
}

fn request_body(case: &Case, question: &str, session: &str) -> Value {
    let mut body = json!({"message": question, "session_id": session, "context": "overview"});
    if !case.asked_agents.is_empty() {
        body["asked_agents"] = json!(case.asked_agents);
    }
    if let Some(mode) = case.mode.as_ref() {
        body["mode"] = json!(mode);
    }
    body
}

async fn ask(url: &str, body: &Value) -> Result<Reply, String> {
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("{url}/api/v1/chat/stream"))
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .header("Origin", url)
        .header("Sec-Fetch-Site", "same-origin")
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|e| format!("the request can't be built: {e}"))?;
    let started = Instant::now();
    let now = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let response = client.request(request).await.map_err(|e| format!("no connection: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let mut reply = Reply::default();
    let mut body = response.into_body();
    let mut pending: Vec<u8> = Vec::new();
    let mut done = false;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| format!("the stream broke: {e}"))?;
        pending.extend_from_slice(frame.data_ref().map_or(&[][..], |d| d));
        while let Some(end) = pending.windows(2).position(|w| w == b"\n\n") {
            let event: Vec<u8> = pending.drain(..end + 2).collect();
            done |= read_event(&String::from_utf8_lossy(&event), now(), &mut reply);
        }
    }
    if done { Ok(reply) } else { Err(String::from("the stream ended without an answer")) }
}

/// Takes one server-sent event. Returns true for the last one, which holds the whole answer.
fn read_event(event: &str, now_ms: u64, reply: &mut Reply) -> bool {
    let field = |name: &str| event.lines().filter_map(|l| l.strip_prefix(name)).map(str::trim).collect::<String>();
    let name = field("event:");
    let data: Value = serde_json::from_str(&field("data:")).unwrap_or(Value::Null);
    let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("");
    match name.as_str() {
        "meta" => reply.request_id = text("request_id").to_string(),
        "delta" if !text("text").trim().is_empty() => {
            reply.first_text_ms.get_or_insert(now_ms);
        }
        "done" => {
            reply.answer = text("answer").to_string();
            reply.total_ms = now_ms;
            return true;
        }
        _ => {}
    }
    false
}

/// The model refused more work. Asking on would only make the limit last longer.
fn is_limit(failure: &str) -> bool {
    ["HTTP 429", "HTTP 503"].iter().any(|code| failure.contains(code))
}

pub async fn run_questions(url: &str, dsn: &str, release: &str, tag: &str, corpus: &Corpus) -> Result<Run, String> {
    let cfg = PgConnectionConfig::from_dsn(dsn)?;
    let facts_before = read_facts(&cfg, corpus).await;
    let mut replies = BTreeMap::new();
    let stop = Arc::new(AtomicBool::new(false));
    // A question that continues a conversation waits until the first one has its answer.
    for follow_up in [false, true] {
        let slots = Arc::new(tokio::sync::Semaphore::new(ASK_AT_ONCE));
        let mut asked = tokio::task::JoinSet::new();
        for case in corpus.cases.iter().filter(|c| c.after.is_some() == follow_up) {
            // Without the expected value there is nothing to grade, so the model is not asked.
            let Some(question) = fill(&case.ask, &facts_before) else { continue };
            let session = format!("eval-{tag}-{}", case.after.as_ref().unwrap_or(&case.id));
            let body = request_body(case, &question, &session);
            let (id, url, slots, stop) = (case.id.clone(), url.to_string(), Arc::clone(&slots), Arc::clone(&stop));
            asked.spawn(async move {
                let _slot = slots.acquire_owned().await;
                if stop.load(Ordering::Relaxed) {
                    return (id, Err(String::from("not asked, because the model had refused more work")));
                }
                let reply = tokio::time::timeout(ANSWER_TIMEOUT, ask(&url, &body))
                    .await
                    .unwrap_or_else(|_| Err(format!("no answer within {} seconds", ANSWER_TIMEOUT.as_secs())));
                if reply.as_ref().err().is_some_and(|e| is_limit(e)) {
                    stop.store(true, Ordering::Relaxed);
                }
                (id, reply)
            });
        }
        while let Some(joined) = asked.join_next().await {
            let (id, reply) = joined.map_err(|e| format!("a question was aborted: {e}"))?;
            replies.insert(id, reply.unwrap_or_else(|e| Reply { failure: Some(e), ..Reply::default() }));
        }
    }
    for reply in replies.values_mut().filter(|r| !r.request_id.is_empty()) {
        reply.record = stored_json(&cfg, &format!("chat:question:{}", reply.request_id)).await?;
    }
    let started = Instant::now();
    let mut newest = started;
    loop {
        for reply in replies.values_mut().filter(|r| !r.request_id.is_empty() && r.number_review.is_none()) {
            reply.number_review = stored_json(&cfg, &format!("chat:number-review:{}", reply.request_id)).await?;
            if reply.number_review.is_some() {
                newest = Instant::now();
            }
        }
        // Without any, the review is turned off. Some answers never get one, because they state no number.
        let some = replies.values().any(|r| r.number_review.is_some());
        let all = replies.values().all(|r| r.number_review.is_some());
        if !some || all || newest.elapsed() > REVIEW_QUIET || started.elapsed() > REVIEW_WAIT {
            break;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    Ok(Run {
        release: release.to_string(),
        corpus_version: corpus.corpus_version.clone(),
        facts_before,
        facts_after: read_facts(&cfg, corpus).await,
        replies,
    })
}

#[cfg(test)]
#[path = "chat_quality_tests.rs"]
mod tests;
