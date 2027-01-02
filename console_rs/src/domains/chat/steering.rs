// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a person adds while the answer to a question is still being looked up. The page sends it to the
//! console, and the look takes it up before its next step. The answer may run on another console than the
//! one that got the words, so they go through the shared state. What no step took up is asked afterwards.

use super::chat_attachment_analyzer::sealed_for;
use super::part3_resourcefamilyspec::parse_stream_request;
use super::planned_evidence::PlannedEvidence;
use super::{enforce_chat_principal_quota, make_sse_event, secure_json_response, validate_same_origin_write_request, ParsedStreamRequest};
use crate::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::Event;
use axum::response::Response;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SHARED: &str = "steer";
/// Longer than any look.
const TTL_SECS: u64 = 300;
const MAX_NOTES: usize = 8;
/// Places in the memory of this console, used when nothing can be shared.
const MAX_RUNS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Added {
    pub(super) id: String,
    pub(super) text: String,
}

type Waiting = Mutex<BTreeMap<String, (Instant, Vec<Added>)>>;

fn here() -> &'static Waiting {
    static WAITING: OnceLock<Waiting> = OnceLock::new();
    WAITING.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The name that the page gave to the running answer. Without one, nothing can be added to it.
pub(super) fn run_of(body: &Value) -> Option<String> {
    let id = body["run_id"].as_str()?.trim();
    let sound = (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    sound.then(|| id.to_string())
}

/// The words as a question of their own would be read. An order to change something and a command start
/// their own question, because they need their own checks.
fn notes_of(body: &Value) -> Vec<Added> {
    body["notes"].as_array().into_iter().flatten().take(MAX_NOTES).filter_map(|note| {
        let id: String = note["id"].as_str()?.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect();
        let read = parse_stream_request(&json!({"message": note["text"]}));
        let own_question = read.mutation_blocked || read.raw_prompt.is_empty() || read.raw_prompt.starts_with('/');
        (!id.is_empty() && !own_question).then_some(Added { id, text: read.raw_prompt })
    }).collect()
}

/// `{"run_id": "...", "notes": [{"id": "...", "text": "..."}]}` with everything that was not taken up so far.
pub(super) async fn api_chat_steer(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(StatusCode::FORBIDDEN, json!({ "error": code, "execution_authority": false }));
    }
    if let Some(resp) = enforce_chat_principal_quota(&state, &headers).await {
        return resp;
    }
    let Some(run) = run_of(&body) else {
        return secure_json_response(StatusCode::BAD_REQUEST, json!({ "ok": false, "error": "run_id_required" }));
    };
    let notes = notes_of(&body);
    let waiting: Vec<&str> = notes.iter().map(|note| note.id.as_str()).collect();
    let answer = json!({ "ok": true, "waiting": waiting });
    if !notes.is_empty() {
        let key = sealed_for(&crate::access_gate::private_data_viewer(&state, &headers).await, &run);
        if !crate::repos::chat::share_sealed(&state.db, SHARED, &key, &notes, TTL_SECS).await {
            keep_here(key, notes);
        }
    }
    secure_json_response(StatusCode::OK, answer)
}

fn keep_here(key: String, notes: Vec<Added>) {
    if let Ok(mut waiting) = here().lock() {
        waiting.retain(|_, (since, _)| since.elapsed() < Duration::from_secs(TTL_SECS));
        if waiting.len() < MAX_RUNS || waiting.contains_key(&key) {
            waiting.insert(key, (Instant::now(), notes));
        }
    }
}

/// Takes up what came in since the last step. Returns whether there was something new.
pub(super) async fn take_up(state: &AppState, req: &ParsedStreamRequest, planned: &mut PlannedEvidence, progress: Option<&tokio::sync::mpsc::Sender<Event>>) -> bool {
    let (Some(run), Some(tx)) = (&req.run_id, progress) else { return false };
    let key = sealed_for(&req.viewer, run);
    let kept = here().lock().ok().and_then(|mut waiting| waiting.remove(&key)).map(|(_, notes)| notes);
    let notes = match kept {
        Some(notes) => notes,
        None => crate::repos::chat::take_sealed(&state.db, SHARED, &key).await.unwrap_or_default(),
    };
    // The page sends again what it has no word of, so one can come twice.
    let ids: Vec<&str> = notes.iter().map(|note| note.id.as_str()).collect();
    if ids.is_empty() {
        return false;
    }
    let _ = tx.send(make_sse_event("steered", &json!({ "ids": ids }))).await;
    let before = planned.added.len();
    for note in &notes {
        if !planned.added.contains(note) {
            planned.added.push(note.clone());
        }
    }
    planned.added.len() > before
}

/// The question for the model with what was added to it.
pub(super) fn question_with(question: &str, added: &[Added]) -> String {
    added.iter().fold(question.to_string(), |text, note| {
        format!("{text}\n\n[ADDED BY THE PERSON WHILE YOU WERE LOOKING. It counts more than the words before it, so turn the look to it now.]\n{}", note.text)
    })
}

/// The question as it is answered and kept in the conversation.
pub(super) fn join(req: &mut ParsedStreamRequest, added: &[Added], english: bool) {
    let label = if english { "Added while looking" } else { "조사 중에 덧붙임" };
    for note in added {
        req.prompt.push_str(&format!("\n\n{label}: {}", note.text));
        req.raw_prompt.push_str(&format!("\n\n{label}: {}", note.text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_that_need_no_check_of_their_own_join_a_running_look() {
        let notes = notes_of(&json!({"notes": [
            {"id": "a-1", "text": "  데이터베이스 쪽부터 봐줘 "},
            {"id": "b", "text": "vm-1 재시작해줘"},
            {"id": "c", "text": "/risks"},
            {"id": "", "text": "no id"},
            {"id": "d", "text": " "},
        ]}));
        assert_eq!(notes, [Added { id: String::from("a-1"), text: String::from("데이터베이스 쪽부터 봐줘") }]);
        let many: Vec<Value> = (0..20).map(|n| json!({"id": format!("n{n}"), "text": "see the network"})).collect();
        assert_eq!(notes_of(&json!({"notes": many})).len(), MAX_NOTES);
    }

    #[test]
    fn a_run_needs_a_name_that_nobody_can_guess_by_chance() {
        assert_eq!(run_of(&json!({"run_id": "00000000-0000-0000-0000-000000000001"})).as_deref(), Some("00000000-0000-0000-0000-000000000001"));
        for bad in [json!("1"), json!("0f8fad5b-d9cb-469f'a165"), json!(null), json!("x".repeat(65))] {
            assert!(run_of(&json!({"run_id": bad})).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_added_words_are_in_the_question_of_the_look_and_of_the_answer() {
        let added = [Added { id: String::from("a"), text: String::from("어제 것만") }];
        assert!(question_with("느린 쿼리", &added).ends_with("어제 것만"));
        assert_eq!(question_with("느린 쿼리", &[]), "느린 쿼리");
        let mut req = parse_stream_request(&json!({"message": "느린 쿼리"}));
        join(&mut req, &added, false);
        assert_eq!(req.prompt, "느린 쿼리\n\n조사 중에 덧붙임: 어제 것만");
        assert_eq!(req.raw_prompt, req.prompt);
    }
}
