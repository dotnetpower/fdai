// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A saved answer that can be brought up to date: the same question is asked again and reads the same
//! records as before. The answer of before stays beside the new one until the next time.

use super::answer_delivery::{file_response, language, minute, turn_of, turn_with};
use super::regular_checks::ask_when_free;
use super::turn_basis::TurnBasis;
use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::settings::fetch_kv_exact;
use fdai_report_studio::answer::Answer;

const KEY: &str = "chat:live-report:";
const MAX_CONTENT: usize = 12_000;
/// The browser waits for the answer, so this stays below the time limit of a gateway.
const DEADLINE: Duration = Duration::from_secs(210);

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

/// Only these drawings are kept, because the rest rests on records that are gone with the next answer.
fn charts(surfaces: &Value) -> Vec<Value> {
    surfaces.as_array().into_iter().flatten().filter(|one| one["kind"] == "metric_line_chart").take(4).cloned().collect()
}

fn short(text: &str) -> String {
    text.chars().take(MAX_CONTENT).collect()
}

/// What makes a saved answer live: its question, and the plan that it was read with.
pub(super) async fn with_question(state: &AppState, store: &SharedChatStore, headers: &HeaderMap, mut report: Value, sent: &Value) -> Value {
    let session = report["session_id"].as_str().unwrap_or_default().to_string();
    let turn = match sent["turn_index"].as_u64() {
        Some(turn) => turn_of(state, store, headers, &session, turn).await,
        // The form of an order knows only the words. A text that was changed by hand stays as it is.
        None => turn_with(state, store, headers, &session, report["content"].as_str().unwrap_or_default()).await,
    };
    let Some(turn) = turn else { return report };
    report["turn_index"] = turn["turn_index"].clone();
    let key = format!("chat:question:{}", turn["request_id"].as_str().unwrap_or_default());
    let asked = fetch_kv_exact(&state.db, &key).await.ok().flatten().map_or(Value::Null, |(record, _)| record);
    report["question"] = turn["user_message"].as_str().unwrap_or_default().chars().take(2000).collect::<String>().into();
    report["content"] = short(turn["assistant_answer"].as_str().unwrap_or_default()).into();
    report["charts"] = charts(&turn["surfaces"]).into();
    report["plan"] = asked["plan"].clone();
    report["answered_at"] = turn["recorded_at"].clone();
    report["lang"] = if sent["lang"] == "en" { "en" } else { "ko" }.into();
    report
}

/// The plan and the owner are for the server.
pub(super) fn shown(mut report: Value) -> Value {
    redact_live_report_entry(&mut report);
    let can_refresh = report["question"].as_str().is_some_and(|question| !question.is_empty());
    if let Some(fields) = report.as_object_mut() {
        fields.remove("plan");
        fields.remove("owner");
        fields.insert(String::from("can_refresh"), can_refresh.into());
    }
    report
}

async fn known(state: &AppState, headers: &HeaderMap, id: &str) -> Result<Value, Response> {
    if !id.starts_with("rep-") || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || id.len() > 64 {
        return Err(refusal(StatusCode::NOT_FOUND, "report_not_found"));
    }
    let viewer = private_data_viewer(state, headers).await;
    match fetch_kv_exact(&state.db, &format!("{KEY}{id}")).await {
        Ok(Some((report, _))) if viewer.may_access(persisted_session_owner(&report)) => Ok(report),
        Ok(_) => Err(refusal(StatusCode::NOT_FOUND, "report_not_found")),
        Err(_) => Err(refusal(StatusCode::SERVICE_UNAVAILABLE, "report_not_readable")),
    }
}

async fn who_changes(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    validate_same_origin_write_request(headers).map_err(|code| refusal(StatusCode::FORBIDDEN, code))?;
    let person = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await;
    let person = person.map_err(|(status, code)| refusal(status, code))?;
    if state.db.mutations_allowed() { Ok(person.id) } else { Err(refusal(StatusCode::FORBIDDEN, "db_writes_disabled")) }
}

/// The report with its new answer. The answer that it had becomes the one of before.
fn renewed(mut report: Value, text: &str, answer: &Value, basis: TurnBasis, now: &str) -> Value {
    report["before"] = json!({ "content": report["content"], "answered_at": report["answered_at"] });
    report["content"] = short(text).into();
    report["charts"] = charts(&answer["surfaces"]).into();
    report["answered_at"] = now.into();
    // A plan that cannot be used again is made anew, and the one that worked stays.
    if !basis.plan.is_null() {
        report["plan"] = basis.plan;
    }
    report
}

/// A report whose text was saved without its turn has no question and stays as it is.
pub(super) async fn api_report_refresh(State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let report = match known(&state, &headers, &id).await {
        Ok(report) => report,
        Err(refused) => return refused,
    };
    let Some(question) = report["question"].as_str().filter(|question| !question.is_empty()) else { return refusal(StatusCode::CONFLICT, "report_without_question") };
    let (viewer, principal) = tokio::join!(private_data_viewer(&state, &headers), crate::access_gate::signed_in_principal(&state, &headers));
    let asker = || Asker {
        viewer: viewer.clone(), auth: SafeAuthHeaders { repeated: true, ..extract_safe_auth_headers(&headers) }, principal: principal.clone(), from_scratch: true,
        plan_again: Some(report["plan"].clone()).filter(|plan| !plan.is_null()),
        trial_procedures: None,
    };
    let ask = json!({ "message": question, "session_id": id, "locale": report["lang"].as_str().unwrap_or("ko"), "include_visuals": true });
    let answered = tokio::time::timeout(DEADLINE, ask_when_free(&state, &store, asker, &ask)).await.unwrap_or(Err("time_limit"));
    let (text, answer, basis) = match answered {
        Ok(answered) => answered,
        Err(code) => return refusal(StatusCode::BAD_GATEWAY, code),
    };
    // Somebody can have deleted it meanwhile.
    let report = match known(&state, &headers, &id).await {
        Ok(report) => renewed(report, &text, &answer, basis, &now_utc_iso()),
        Err(refused) => return refused,
    };
    let once = format!("{id}-{}", crate::repos::operations::investigations::new_id());
    match state.db.execute_audited_kv_mutation(&format!("{KEY}{id}"), &report.to_string(), &person, "chat_live_report_save", &once).await {
        Ok(_) => secure_json_response(StatusCode::OK, json!({ "report": shown(report) })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "report_not_saved"),
    }
}

pub(super) async fn api_report_delete(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let report = match known(&state, &headers, &id).await {
        Ok(report) => report,
        Err(refused) => return refused,
    };
    // The audit log keeps who deleted what, and not the words of the answer.
    let record = json!({ "report_id": id, "title": report["title"], "by": person, "at": now_utc_iso() }).to_string();
    if state.db.execute_audited_kv_mutation("chat:last-deleted-report", &record, &person, "chat_live_report_delete", &format!("chat-report-deleted:{id}:{}", crate::repos::operations::investigations::new_id())).await.is_err() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "report_not_saved");
    }
    let sql = format!("DELETE FROM state_kv WHERE key = {}", fdai_adapter_postgres::pg_quote_literal(&format!("{KEY}{id}")));
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
    match state.db.change_shared_chat_state(&sql).await {
        Ok(_) => secure_json_response(StatusCode::OK, json!({ "deleted": true })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "report_not_saved"),
    }
}

#[derive(Deserialize)]
pub(super) struct FileQuery {
    format: Option<String>,
}

pub(super) async fn api_report_file(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(asked): Query<FileQuery>) -> Response {
    let report = match known(&state, &headers, &id).await {
        Ok(report) => shown(report),
        Err(refused) => return refused,
    };
    let text = |key: &str| report[key].as_str().unwrap_or_default();
    let (title, question) = (text("title"), text("question"));
    let question = if question.starts_with(title) { question.to_string() } else { format!("{title}\n{question}") };
    let at = if text("answered_at").is_empty() { text("recorded_at") } else { text("answered_at") };
    let charts = report["charts"].as_array().map_or(&[][..], Vec::as_slice);
    let answer = Answer::new(language(report["lang"].as_str()), &question, &minute(at), text("content"), charts);
    file_response(answer, asked.format.as_deref().unwrap_or_default()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renewed_report_keeps_the_answer_of_before_and_its_plan() {
        let old = json!({ "report_id": "rep-1", "question": "q", "content": "2대", "answered_at": "a", "plan": { "intent": "answer" }, "owner": "o" });
        let surfaces = json!({ "surfaces": [{ "kind": "metric_line_chart" }, { "kind": "order" }] });
        let new = renewed(old, "3대", &surfaces, TurnBasis::default(), "b");
        assert_eq!((&new["content"], &new["before"]["content"], &new["before"]["answered_at"]), (&json!("3대"), &json!("2대"), &json!("a")));
        assert_eq!((new["charts"].as_array().map(Vec::len), &new["plan"]["intent"]), (Some(1), &json!("answer")));
        let again = renewed(new, "4대", &Value::Null, TurnBasis { plan: json!({ "intent": "new" }), records: Vec::new() }, "c");
        assert!(again["before"]["before"].is_null() && again["before"]["content"] == "3대" && again["plan"]["intent"] == "new");
        let seen = shown(again);
        assert!(seen["plan"].is_null() && seen["owner"].is_null() && seen["can_refresh"] == true);
        assert_eq!(shown(json!({ "title": "old", "content": "x" }))["can_refresh"], false);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_saved_answer_brings_its_question_and_its_plan() {
        let graph = crate::repos::test_graph::TestGraph::create("living_report", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES ('chat:session:s1', '{\"session_id\": \"s1\", \"owner\": \"\", \"title\": \"t\", \"updated_at\": \"2027-01-01T00:00:00Z\", \"turns\": [\
                   {\"turn_index\": 0, \"request_id\": \"r0\", \"user_message\": \"first\", \"assistant_answer\": \"one\", \"recorded_at\": \"2027-01-01T00:00:00Z\"}, \
                   {\"turn_index\": 1, \"request_id\": \"r1\", \"user_message\": \"how many\", \"assistant_answer\": \"two\", \"recorded_at\": \"2027-01-01T00:00:00Z\", \
                    \"surfaces\": [{\"kind\": \"metric_line_chart\"}]}]}'), \
                 ('chat:question:r1', '{\"plan\": {\"intent\": \"answer\", \"lookups\": [{\"source\": \"resource\"}]}}')",
            )
            .await;
        let mut state = crate::AppState::from_repo_root(std::path::PathBuf::from("."), String::from("http://127.0.0.1:9"));
        state.db = graph.writable();
        let store: SharedChatStore = Arc::new(RwLock::new(ChatMemoryStore::default()));
        let headers = HeaderMap::new();
        let draft = |turn: u64, content: &str| json!({ "report_id": "rep-1", "title": "how many", "session_id": "s1", "turn_index": turn, "content": content, "owner": "" });
        let saved = with_question(&state, &store, &headers, draft(1, "sent by the page"), &json!({ "turn_index": 1, "lang": "en" })).await;
        let by_words = with_question(&state, &store, &headers, draft(0, "two"), &json!({})).await;
        let by_hand = with_question(&state, &store, &headers, draft(0, "changed by hand"), &json!({})).await;
        graph.run(&format!("INSERT INTO state_kv VALUES ('chat:live-report:rep-1', '{saved}')")).await;
        let file = api_report_file(State(state.clone()), headers.clone(), Path(String::from("rep-1")), Query(FileQuery { format: Some(String::from("docx")) })).await;
        let missing = api_report_file(State(state.clone()), headers.clone(), Path(String::from("rep-2")), Query(FileQuery { format: Some(String::from("docx")) })).await;
        let odd = known(&state, &headers, "rep-1' OR '1'='1").await;
        graph.remove().await;

        assert_eq!((&saved["question"], &saved["content"], &saved["plan"]["intent"], &saved["lang"]), (&json!("how many"), &json!("two"), &json!("answer"), &json!("en")), "the words come from the record");
        assert_eq!((&by_words["question"], &by_words["turn_index"], &by_words["lang"]), (&json!("how many"), &json!(1), &json!("ko")));
        assert!(by_hand["question"].is_null() && by_hand["content"] == "changed by hand");
        assert_eq!((file.status(), missing.status(), odd.is_err()), (StatusCode::OK, StatusCode::NOT_FOUND, true));
        let bytes = to_bytes(file.into_body(), 1 << 20).await.expect("file");
        assert!(bytes.starts_with(b"PK"));
    }
}
