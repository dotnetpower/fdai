// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The stored investigations of the background work list (`chat:investigation:<id>`).

use super::*;
use crate::access_gate::PrivateDataViewer;
use fdai_adapter_postgres::pg_quote_literal;
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:investigation:";
/// How long an investigation waits for a free place, and how long it may run.
pub(crate) const WAIT_SECONDS: u64 = 300;
pub(crate) const RUN_SECONDS: u64 = 600;
/// The name in the change record when the Console itself writes the progress.
pub(crate) const RUNNER: &str = "console-investigation";
const LISTED: usize = 50;
const MAX_ANSWER_CHARS: usize = 12_000;
const SUMMARY_CHARS: usize = 160;

/// Later than this, nobody works on it any more: the Console that did was stopped.
const LOST_AFTER_SECONDS: i64 = (WAIT_SECONDS + RUN_SECONDS + 60) as i64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Investigation {
    pub(crate) id: String,
    /// The account of the person who asked. Empty on a Console without a sign-in check.
    pub(crate) owner: String,
    pub(crate) resource: String,
    pub(crate) question: String,
    pub(crate) lang: String,
    pub(crate) status: String,
    pub(crate) reason: String,
    pub(crate) created_at: i64,
    pub(crate) started_at: i64,
    pub(crate) ended_at: i64,
    pub(crate) answer: String,
    pub(crate) evidence_count: usize,
    pub(crate) measurement_status: String,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0))
}

/// Unique for this server, process and moment. It is a name and not a secret: every read checks the owner.
pub(crate) fn new_id() -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let turn = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{nanos:016x}{:08x}{turn:08x}", std::process::id())
}

/// The first sentence of an answer that is written in Markdown.
pub(crate) fn first_line(answer: &str) -> String {
    answer
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with(['#', '|', '`', '-', '>']))
        .unwrap_or("")
        .replace("**", "")
        .replace('`', "")
        .chars()
        .take(SUMMARY_CHARS)
        .collect()
}

impl Investigation {
    pub(crate) fn asked(owner: &str, resource: &str, question: &str, lang: &str) -> Self {
        Self {
            id: new_id(),
            owner: owner.to_string(),
            resource: resource.to_string(),
            question: question.to_string(),
            lang: lang.to_string(),
            status: String::from("queued"),
            created_at: now(),
            ..Self::default()
        }
    }

    /// The conversation that holds the question and the answer, so that the person can ask further.
    pub(crate) fn session_id(&self) -> String {
        format!("investigation-{}", self.id)
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    pub(crate) fn start(&mut self) {
        self.status = String::from("running");
        self.started_at = now();
    }

    pub(crate) fn end(&mut self, status: &str, reason: &str) {
        self.status = status.to_string();
        self.reason = reason.to_string();
        self.ended_at = now();
    }

    /// Takes the answer of the chat. An empty answer is a failure and not a result.
    pub(crate) fn answered(&mut self, chat: &Value) {
        let answer = chat["answer"].as_str().unwrap_or("").trim();
        if answer.is_empty() {
            return self.end("failed", "chat_did_not_answer");
        }
        self.answer = answer.chars().take(MAX_ANSWER_CHARS).collect();
        self.evidence_count = chat["citations"].as_array().map_or(0, Vec::len);
        self.measurement_status = chat["measurement_status"].as_str().unwrap_or("").to_string();
        self.end("succeeded", "");
    }

    /// Work of a Console that was stopped never ends by itself.
    fn seen_at(mut self, moment: i64) -> Self {
        if self.is_active() && moment - self.created_at > LOST_AFTER_SECONDS {
            self.status = String::from("failed");
            self.reason = String::from("process_lost");
        }
        self
    }

    fn row(&self) -> Value {
        let at = |seconds: i64| if seconds > 0 { json!(seconds * 1000) } else { Value::Null };
        json!({
            "task_source": "operator_task",
            "task_id": self.id,
            "task_kind": "read_investigation",
            "status": self.status,
            "reason": self.reason,
            "resource": self.resource,
            "request_summary": self.question,
            "result_summary": first_line(&self.answer),
            "answer": self.answer,
            "evidence_count": self.evidence_count,
            "measurement_status": self.measurement_status,
            "session_id": self.session_id(),
            "created_ms": at(self.created_at),
            "started_ms": at(self.started_at),
            "ended_ms": at(self.ended_at),
        })
    }
}

fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn found(db: &DbHandle, condition: &str, limit: usize) -> Result<Vec<Investigation>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every condition is constant text with quoted literals or a checked ID
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE '{KEY}%' AND {condition} \
         ORDER BY (value->>'created_at')::bigint DESC LIMIT {limit}"
    );
    let moment = now();
    Ok(db
        .query_single_readonly(&sql)
        .await?
        .rows
        .iter()
        .filter_map(|row| serde_json::from_value::<Investigation>(parse_json_cell(row, 0)).ok())
        .map(|task| task.seen_at(moment))
        .collect())
}

pub(crate) async fn read(db: &DbHandle, id: &str) -> Result<Option<Investigation>, String> {
    if !is_id(id) {
        return Ok(None);
    }
    Ok(found(db, &format!("key = '{KEY}{id}'"), 1).await?.pop())
}

/// How many investigations of one person wait or run.
pub(crate) async fn active_count(db: &DbHandle, owner: &str) -> Result<usize, String> {
    let owner = pg_quote_literal(owner);
    let open = format!("value->>'owner' = {owner} AND value->>'status' IN ('queued', 'running')");
    Ok(found(db, &open, LISTED).await?.iter().filter(|task| task.is_active()).count())
}

/// The newest investigations that this person may see.
pub(crate) async fn listed(db: &DbHandle, viewer: &PrivateDataViewer) -> Result<Vec<Value>, String> {
    let own = viewer.owner_condition("(value->>'owner')");
    Ok(found(db, &own, LISTED).await?.iter().map(Investigation::row).collect())
}

pub(crate) async fn save(db: &DbHandle, task: &Investigation, by: &str) -> Result<(), String> {
    let value = serde_json::to_string(task).map_err(|e| e.to_string())?;
    let once = format!("{}:{}", task.id, task.status);
    db.execute_audited_kv_mutation(&format!("{KEY}{}", task.id), &value, by, "chat_investigation", &once)
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_shows_the_first_sentence_and_not_a_heading() {
        assert_eq!(first_line("## Result\n\n| a | b |\n**It** `restarted`.\nMore"), "It restarted.");
        assert_eq!(first_line("The source is `*`."), "The source is *.");
        assert_eq!(first_line("## Only a heading"), "");
    }

    #[test]
    fn work_of_a_stopped_console_does_not_run_forever() {
        let mut task = Investigation::asked("ann", "vm-1", "why", "ko");
        let asked = task.created_at;
        assert_eq!(task.clone().seen_at(asked + LOST_AFTER_SECONDS).status, "queued");
        let lost = task.clone().seen_at(asked + LOST_AFTER_SECONDS + 1);
        assert_eq!((lost.status.as_str(), lost.reason.as_str()), ("failed", "process_lost"));
        task.end("succeeded", "");
        assert_eq!(task.seen_at(asked + 99_999).status, "succeeded");
    }

    #[test]
    fn an_id_never_carries_sql() {
        assert!(is_id(&Investigation::asked("", "a", "b", "ko").id));
        assert!(!is_id("' OR true --"));
        assert!(!is_id(""));
    }
}
