// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Investigations that go on while the person does something else. The question gets the same answer as in
//! the chat, with the rights of the person who asked, and the answer waits in the list of background work.
//! An investigation only reads. A request to change something is refused before it starts.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::operations::investigations::{self as records, Investigation};

/// How many investigations one Console carries out at the same time.
const AT_ONCE: usize = 2;
static PLACES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(AT_ONCE);
/// How many investigations of one person may wait or run.
const ACTIVE_PER_PERSON: usize = 3;
const MAX_QUESTION_CHARS: usize = 500;
const MAX_RESOURCE_CHARS: usize = 120;

#[derive(Clone, Copy)]
struct Pace {
    /// How long an investigation waits for a free place.
    wait: Duration,
    /// How long it may take once it started.
    run: Duration,
    /// How often it looks whether the person cancelled it.
    look: Duration,
    /// How long it waits when the chat is busy.
    busy: Duration,
}

const PACE: Pace = Pace {
    wait: Duration::from_secs(records::WAIT_SECONDS),
    run: Duration::from_secs(records::RUN_SECONDS),
    look: Duration::from_secs(3),
    busy: Duration::from_secs(20),
};

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

fn asked_text(body: &Value, field: &str, max: usize) -> Option<String> {
    let text = body.get(field)?.as_str()?.trim();
    (!text.is_empty() && text.chars().count() <= max && !text.chars().any(|c| c.is_control() && c != '\n'))
        .then(|| redact_sensitive_text(text))
}

/// The question as the chat gets it.
fn chat_question(task: &Investigation) -> Value {
    let message = if task.lang == "en" {
        format!("Resource {}: {}", task.resource, task.question)
    } else {
        format!("리소스 {}: {}", task.resource, task.question)
    };
    json!({
        "message": message, "session_id": task.session_id(), "locale": task.lang, "include_visuals": false
    })
}

pub(super) async fn api_investigation_start(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    mut headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refusal(StatusCode::FORBIDDEN, code);
    }
    let policy = MutationAuthPolicy::operator_write();
    let person = match verify_mutation_actor(&headers, state.db.is_configured(), policy).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code),
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let (Some(resource), Some(question)) =
        (asked_text(&body, "resource", MAX_RESOURCE_CHARS), asked_text(&body, "question", MAX_QUESTION_CHARS))
    else {
        return refusal(StatusCode::BAD_REQUEST, "resource_and_question_needed");
    };
    if detect_mutation_intent(&question) {
        return refusal(StatusCode::UNPROCESSABLE_ENTITY, "investigation_only_reads");
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let active = match records::active_count(&state.db, viewer.owner_id()).await {
        Ok(active) => active,
        Err(_) => return refusal(StatusCode::SERVICE_UNAVAILABLE, "investigations_not_readable"),
    };
    if active >= ACTIVE_PER_PERSON {
        return refusal(StatusCode::TOO_MANY_REQUESTS, "too_many_investigations");
    }
    let lang = if body["lang"] == "en" { "en" } else { "ko" };
    let task = Investigation::asked(viewer.owner_id(), &resource, &question, lang);
    if records::save(&state.db, &task, &person.id).await.is_err() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "investigation_not_saved");
    }
    // The body of the question is another one than the body of this request.
    headers.remove(header::CONTENT_LENGTH);
    headers.remove(header::TRANSFER_ENCODING);
    let id = task.id.clone();
    let payload = chat_question(&task).to_string();
    tokio::spawn(async move {
        let db = state.db.clone();
        let ask = || {
            let answer = api_chat_messages(
                State(state.clone()),
                Extension(store.clone()),
                headers.clone(),
                Body::from(payload.clone()),
            );
            async move {
                let answer = answer.await;
                let status = answer.status();
                let body = to_bytes(answer.into_body(), 4 * 1024 * 1024).await.unwrap_or_default();
                (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
            }
        };
        carry_out(&db, task, PACE, ask).await;
    });
    secure_json_response(StatusCode::ACCEPTED, json!({ "task_id": id, "status": "queued", "read_only": true }))
}

pub(super) async fn api_investigation_cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refusal(StatusCode::FORBIDDEN, code);
    }
    let policy = MutationAuthPolicy::operator_write();
    let person = match verify_mutation_actor(&headers, state.db.is_configured(), policy).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code),
    };
    let viewer = private_data_viewer(&state, &headers).await;
    let mut task = match records::read(&state.db, &id).await {
        Ok(Some(task)) if viewer.may_access(&task.owner) || viewer.is_owner_role() => task,
        // Somebody else's investigation looks the same as one that does not exist.
        Ok(_) => return refusal(StatusCode::NOT_FOUND, "investigation_not_found"),
        Err(_) => return refusal(StatusCode::SERVICE_UNAVAILABLE, "investigations_not_readable"),
    };
    if !task.is_active() {
        return refusal(StatusCode::CONFLICT, "investigation_already_ended");
    }
    task.end("cancelled", "cancelled_by_person");
    if records::save(&state.db, &task, &person.id).await.is_err() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "investigation_not_saved");
    }
    secure_json_response(StatusCode::OK, json!({ "task_id": id, "status": "cancelled" }))
}

/// Comes back when the person cancelled the investigation. The request can reach another Console.
async fn cancelled(db: &crate::db::DbHandle, id: &str, look: Duration) {
    loop {
        tokio::time::sleep(look).await;
        if matches!(records::read(db, id).await, Ok(Some(task)) if task.status == "cancelled") {
            return;
        }
    }
}

async fn carry_out<A, F>(db: &crate::db::DbHandle, mut task: Investigation, pace: Pace, ask: A)
where
    A: Fn() -> F,
    F: std::future::Future<Output = (StatusCode, Value)>,
{
    let id = task.id.clone();
    let work = async {
        let Ok(Ok(_place)) = tokio::time::timeout(pace.wait, PLACES.acquire()).await else {
            task.end("failed", "no_free_place");
            return;
        };
        task.start();
        let started = records::save(db, &task, records::RUNNER).await;
        if started.is_err() {
            task.end("failed", "progress_not_saved");
            return;
        }
        let answered = tokio::time::timeout(pace.run, async {
            loop {
                let (status, answer) = ask().await;
                if status != StatusCode::TOO_MANY_REQUESTS {
                    return (status, answer);
                }
                tokio::time::sleep(pace.busy).await;
            }
        });
        match answered.await {
            Ok((StatusCode::OK, answer)) => task.answered(&answer),
            Ok(_) => task.end("failed", "chat_did_not_answer"),
            Err(_) => task.end("timed_out", "time_limit"),
        }
    };
    tokio::select! {
        () = work => {}
        () = cancelled(db, &id, pace.look) => return,
    }
    // A cancellation of the last seconds stays.
    if matches!(records::read(db, &id).await, Ok(Some(stored)) if stored.status == "cancelled") {
        return;
    }
    if let Err(reason) = records::save(db, &task, records::RUNNER).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] the result of investigation {id} was not saved: {}", reason.escape_debug());
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    const QUICK: Pace = Pace {
        wait: Duration::from_secs(5),
        run: Duration::from_millis(1500),
        look: Duration::from_millis(100),
        busy: Duration::from_millis(50),
    };

    #[test]
    fn a_question_needs_both_parts_and_stays_short() {
        let body = json!({ "resource": " vm-1 ", "question": "", "long": "x".repeat(121), "bell": "a\u{7}" });
        assert_eq!(asked_text(&body, "resource", 120).as_deref(), Some("vm-1"));
        for field in ["question", "long", "bell", "missing"] {
            assert_eq!(asked_text(&body, field, 120), None, "{field}");
        }
    }

    #[test]
    fn the_chat_gets_the_resource_the_language_and_an_own_conversation() {
        let task = Investigation::asked("ann", "vm-1", "왜 다시 시작했나요?", "ko");
        let asked = chat_question(&task);
        assert_eq!(asked["message"], "리소스 vm-1: 왜 다시 시작했나요?");
        assert_eq!(asked["locale"], "ko");
        let session = asked["session_id"].as_str().expect("session");
        assert!(crate::repos::chat::is_safe_chat_session_key(session), "{session}");
        assert_ne!(session, Investigation::asked("ann", "vm-1", "q", "ko").session_id());
    }

    async fn stored(db: &crate::db::DbHandle, id: &str) -> Investigation {
        records::read(db, id).await.expect("read").expect("stored")
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_investigation_ends_with_an_answer_a_reason_or_a_cancellation() {
        let graph = TestGraph::create("investigations", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())").await;
        let db = graph.writable();
        let new = |owner: &str| Investigation::asked(owner, "vm-1", "why", "en");
        let begin = |task: &Investigation| {
            let (db, task) = (db.clone(), task.clone());
            async move { records::save(&db, &task, "ann").await.expect("saved") }
        };

        let busy_first = AtomicUsize::new(0);
        let good = new("ann");
        begin(&good).await;
        carry_out(&db, good.clone(), QUICK, || {
            let turn = busy_first.fetch_add(1, Ordering::SeqCst);
            async move {
                if turn == 0 {
                    return (StatusCode::TOO_MANY_REQUESTS, Value::Null);
                }
                (StatusCode::OK, json!({ "answer": "## Result\n**It restarted** at 9.", "citations": [{ "id": "c1" }], "measurement_status": "measured" }))
            }
        })
        .await;

        let refused = new("ann");
        begin(&refused).await;
        carry_out(&db, refused.clone(), QUICK, || async { (StatusCode::BAD_GATEWAY, Value::Null) }).await;
        let empty = new("ann");
        begin(&empty).await;
        carry_out(&db, empty.clone(), QUICK, || async { (StatusCode::OK, json!({ "answer": " " })) }).await;
        let slow = new("ann");
        begin(&slow).await;
        carry_out(&db, slow.clone(), QUICK, || std::future::pending()).await;

        let stopped = new("bob");
        begin(&stopped).await;
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let running = stored(&db, &stopped.id).await;
            assert_eq!(running.status, "running");
            assert_eq!(records::active_count(&db, "bob").await, Ok(1));
            let mut ended = running;
            ended.end("cancelled", "cancelled_by_person");
            records::save(&db, &ended, "bob").await.expect("saved");
        };
        tokio::join!(carry_out(&db, stopped.clone(), QUICK, || std::future::pending()), cancel);

        let mut ends = Vec::new();
        for task in [&good, &refused, &empty, &slow, &stopped] {
            let end = stored(&db, &task.id).await;
            ends.push((end.status, end.reason));
        }
        let answer = stored(&db, &good.id).await;
        let viewer = |id: &str, owner| PrivateDataViewer::signed_in(id, owner);
        let ann = records::listed(&db, &viewer("ann", false)).await.expect("list");
        let bob = records::listed(&db, &viewer("bob", false)).await.expect("list");
        let left = records::active_count(&db, "ann").await;
        drop(db);
        graph.remove().await;

        let end = |status: &str, reason: &str| (status.to_string(), reason.to_string());
        assert_eq!(
            ends,
            [
                end("succeeded", ""),
                end("failed", "chat_did_not_answer"),
                end("failed", "chat_did_not_answer"),
                end("timed_out", "time_limit"),
                end("cancelled", "cancelled_by_person"),
            ]
        );
        assert!(answer.answer.contains("It restarted"));
        assert_eq!((ann.len(), bob.len(), left), (4, 1, Ok(0)), "everybody sees only the own investigations");
        let row = ann.iter().find(|row| row["task_id"] == good.id.as_str()).expect("row");
        assert_eq!(row["result_summary"], "It restarted at 9.");
        assert_eq!(row["evidence_count"], 1);
    }
}
