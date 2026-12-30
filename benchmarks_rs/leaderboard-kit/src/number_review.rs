// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Measures the number review of the chat: how many wrong numbers it finds, and how many right ones it
//! takes for wrong. The cases hold invented records, so nothing here comes from a real environment.

use fdai_domain_core::conversation_grounding::number_claims::{judge_numbers, stated_numbers, NumberFinding, NumberReview, RecordBlock};
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

/// The operator service reads this many at once and refuses the rest.
const READ_AT_ONCE: usize = 2;
const READING_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cases {
    pub schema_version: String,
    pub cases: Vec<Case>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub question: String,
    pub records: Vec<Value>,
    /// Every number in it says what its record says.
    pub right: String,
    pub wrong: Vec<WrongAnswer>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrongAnswer {
    pub answer: String,
    /// The wrong numbers, counted from 1 over all amounts of the answer.
    pub marks: Vec<usize>,
}

/// One answer with the reading that the model gave of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reading {
    pub case: String,
    /// 0 is the right answer, 1 the first wrong one.
    pub answer: usize,
    pub reading: String,
    /// The second look at the numbers that did not fit. Empty when all of them did.
    #[serde(default)]
    pub second_look: String,
    pub failure: Option<String>,
    pub model: String,
    pub prompt_version: String,
    pub duration_ms: u64,
    pub tokens: u64,
}

impl Case {
    fn blocks(&self) -> Vec<RecordBlock> {
        self.records.iter().map(RecordBlock::from_json).collect()
    }

    /// `(answer, wrong marks)`, the right answer first.
    fn answers(&self) -> Vec<(&str, &[usize])> {
        std::iter::once((self.right.as_str(), &[][..])).chain(self.wrong.iter().map(|w| (w.answer.as_str(), w.marks.as_slice()))).collect()
    }
}

/// What the review made of the saved readings. No model takes part, so the same readings give the same
/// result.
#[must_use]
pub fn report(cases: &Cases, readings: &[Reading]) -> Value {
    let (mut wrong, mut found, mut right, mut false_alarms, mut not_read) = (0, 0, 0, 0, 0);
    let mut mistakes: Vec<Value> = Vec::new();
    for case in &cases.cases {
        let blocks = case.blocks();
        for (i, (answer, marks)) in case.answers().into_iter().enumerate() {
            let reading = readings.iter().find(|r| r.case == case.id && r.answer == i);
            let review = match stated_numbers(answer).len() {
                0 => Some(NumberReview::default()),
                _ => reading.and_then(|r| Some(judge_numbers(answer, &blocks, &r.reading, &case.question)?.settled(&r.second_look))),
            };
            let Some(review) = review else {
                not_read += 1;
                let reason = reading.and_then(|r| r.failure.clone()).unwrap_or_else(|| String::from("no reading"));
                mistakes.push(json!({"case": case.id, "answer": i, "not_read": reason}));
                continue;
            };
            let flagged: Vec<usize> = review.findings.iter().map(|f| f.mark).collect();
            wrong += marks.len();
            right += review.fits + review.findings.len() - marks.len().min(review.fits + review.findings.len());
            found += marks.iter().filter(|m| flagged.contains(m)).count();
            let alarms: Vec<&usize> = flagged.iter().filter(|m| !marks.contains(m)).collect();
            false_alarms += alarms.len();
            let missed: Vec<&usize> = marks.iter().filter(|m| !flagged.contains(m)).collect();
            if !alarms.is_empty() || !missed.is_empty() {
                mistakes.push(json!({"case": case.id, "answer": i, "text": answer, "missed": missed, "false_alarms": alarms, "result": review.to_json()}));
            }
        }
    }
    let mut times: Vec<u64> = readings.iter().filter(|r| r.failure.is_none()).map(|r| r.duration_ms).collect();
    times.sort_unstable();
    let at = |percent: usize| times.len().checked_sub(1).map(|last| times[(times.len() * percent / 100).min(last)]);
    json!({
        "models": readings.iter().map(|r| r.model.as_str()).filter(|m| !m.is_empty()).collect::<std::collections::BTreeSet<_>>(),
        "prompt_versions": readings.iter().map(|r| r.prompt_version.as_str()).filter(|m| !m.is_empty()).collect::<std::collections::BTreeSet<_>>(),
        "wrong_numbers": wrong, "found": found,
        "right_numbers": right, "false_alarms": false_alarms,
        "answers_not_read": not_read,
        "duration_ms": {"p50": at(50), "p95": at(95)},
        "tokens": readings.iter().map(|r| r.tokens).sum::<u64>(),
        "mistakes": mistakes,
    })
}

async fn read_one(url: &str, body: &Value) -> Result<Value, String> {
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("{url}/chat/number-reading"))
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|e| format!("the request can't be built: {e}"))?;
    let response = client.request(request).await.map_err(|e| format!("no connection: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let bytes = response.into_body().collect().await.map_err(|e| format!("the answer broke: {e}"))?.to_bytes();
    let reply: Value = serde_json::from_slice(&bytes).map_err(|e| format!("no JSON: {e}"))?;
    match reply["available"].as_bool() {
        Some(true) => Ok(reply),
        _ => Err(reply["reason"].as_str().unwrap_or("no reading").to_string()),
    }
}

/// The reading and, when a number does not fit, the second look at it.
async fn read_twice(url: &str, body: &Value, reading: &mut Reading) -> Result<(), String> {
    let text = |key: &str| body[key].as_str().unwrap_or("");
    let blocks: Vec<RecordBlock> = body["records"].as_array().into_iter().flatten().map(RecordBlock::from_json).collect();
    let tokens = |v: &Value| v["usage"]["input_tokens"].as_u64().unwrap_or(0) + v["usage"]["output_tokens"].as_u64().unwrap_or(0);
    let first = read_one(url, body).await?;
    let said = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_string();
    reading.reading = said(&first, "reading");
    reading.model = said(&first, "model");
    reading.prompt_version = said(&first, "prompt_version");
    reading.duration_ms = first["duration_ms"].as_u64().unwrap_or(0);
    reading.tokens = tokens(&first);
    let review = judge_numbers(text("answer"), &blocks, &reading.reading, text("question"));
    let Some(review) = review.filter(|r| !r.findings.is_empty()) else { return Ok(()) };
    let mut again = body.clone();
    again["doubts"] = review.findings.iter().map(NumberFinding::to_json).collect();
    let second = read_one(url, &again).await?;
    reading.second_look = said(&second, "reading");
    reading.duration_ms += second["duration_ms"].as_u64().unwrap_or(0);
    reading.tokens += tokens(&second);
    Ok(())
}

/// Lets the operator service at `url` read every answer of the cases. It stops at the first refusal,
/// because asking on would only make a limit last longer.
pub async fn read_cases(url: &str, cases: &Cases) -> Vec<Reading> {
    let mut jobs: Vec<(Reading, Value)> = Vec::new();
    for case in &cases.cases {
        for (i, (answer, _)) in case.answers().into_iter().enumerate().filter(|(_, (answer, _))| !stated_numbers(answer).is_empty()) {
            let body = json!({"question": case.question, "answer": answer, "records": case.records});
            jobs.push((Reading { case: case.id.clone(), answer: i, ..Reading::default() }, body));
        }
    }
    let mut out = Vec::new();
    for pair in jobs.chunks(READ_AT_ONCE) {
        let mut asked = tokio::task::JoinSet::new();
        for (mut reading, body) in pair.iter().cloned() {
            let url = url.to_string();
            asked.spawn(async move {
                let done = tokio::time::timeout(READING_TIMEOUT, read_twice(&url, &body, &mut reading)).await;
                reading.failure = done.unwrap_or_else(|_| Err(String::from("no answer in time"))).err();
                reading
            });
        }
        let mut refused = false;
        for reading in asked.join_all().await {
            refused |= reading.failure.is_some();
            out.push(reading);
        }
        if refused {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../../../eval/number-review/cases.v1.json")).expect("the case file is valid")
    }

    #[test]
    fn every_marked_number_exists() {
        for case in cases().cases {
            assert!(!case.wrong.is_empty() && !case.blocks().is_empty(), "{}", case.id);
            for (answer, marks) in case.answers() {
                let numbers = stated_numbers(answer).len();
                assert!(marks.iter().all(|m| (1..=numbers).contains(m)), "{}: {answer}", case.id);
            }
        }
    }

    #[test]
    fn the_report_tells_a_missed_number_from_a_false_alarm() {
        let cases = Cases { schema_version: String::new(), cases: cases().cases.into_iter().filter(|c| c.id == "filtered-zero").collect() };
        let row = |differs: &[&str]| json!({"numbers": [{"n": 1, "at": ["R1.0"], "values": ["0"], "how": "same", "differs": differs}]}).to_string();
        let run = |right: &[&str], wrong: &[&str]| {
            let second_look = String::from(r#"{"doubts":[{"n":1,"false":true}]}"#);
            let reading = |answer: usize, reading: String| Reading {
                case: String::from("filtered-zero"),
                answer,
                reading,
                second_look: second_look.clone(),
                ..Reading::default()
            };
            let r = report(&cases, &[reading(0, row(right)), reading(1, row(wrong))]);
            (r["found"].as_u64(), r["false_alarms"].as_u64(), r["right_numbers"].as_u64())
        };
        assert_eq!(run(&[], &["target"]), (Some(1), Some(0), Some(1)));
        assert_eq!(run(&["target"], &[]), (Some(0), Some(1), Some(1)));
        assert_eq!(report(&cases, &[])["answers_not_read"], 2);
    }
}
