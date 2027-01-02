// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Saved log queries: the page and the chat keep a query that gave a good answer, and the look into Azure
//! gets those that may fit the next question. Running one is the same checked read as any other query.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::chat::saved_queries::{self as records, SavedQuery};
use crate::repos::operations::investigations::new_id;
use fdai_domain_core::conversation_grounding::azure_reads::checked_log_query;

const MAX_NAME: usize = 80;
const MAX_ABOUT: usize = 200;
const MAX_QUERY: usize = 2000;
const MAX_HOURS: u64 = 168;
/// What the saved queries may take of the request to the model.
const SHOWN_CHARS: usize = 7000;

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

/// The words in braces that stand for a value of the question. A brace with anything else belongs to KQL.
pub(super) fn blanks(query: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for part in query.split('{').skip(1) {
        let Some((word, _)) = part.split_once('}') else { continue };
        let is_name = !word.is_empty() && word.chars().count() <= 30 && word.chars().all(|c| c.is_alphanumeric() || c == '_') && !word.chars().all(|c| c.is_ascii_digit());
        if is_name && !found.iter().any(|known| known == word) {
            found.push(word.to_string());
        }
    }
    found
}

fn edited(mut saved: SavedQuery, body: &Value) -> Result<SavedQuery, &'static str> {
    let text = |field: &str, most: usize| {
        let text = body[field].as_str()?.trim();
        (text.chars().count() <= most && !text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))).then(|| redact_sensitive_text(text))
    };
    let named = |field: &str| !body[field].is_null();
    if named("name") {
        saved.name = text("name", MAX_NAME).ok_or("invalid_name")?.replace(['\n', '\r', '"'], " ");
    }
    if named("about") {
        saved.about = text("about", MAX_ABOUT).ok_or("invalid_about")?;
    }
    if named("target") {
        saved.target = text("target", 400).ok_or("invalid_target")?;
    }
    if named("query") {
        saved.query = text("query", MAX_QUERY).ok_or("invalid_query")?;
    }
    if named("hours") {
        saved.hours = body["hours"].as_u64().filter(|hours| (1..=MAX_HOURS).contains(hours)).and_then(|hours| u32::try_from(hours).ok()).ok_or("invalid_hours")?;
    }
    if saved.name.is_empty() {
        return Err("invalid_name");
    }
    if saved.target.is_empty() || !saved.target.chars().all(|c| c.is_ascii_alphanumeric() || "-_.()/".contains(c)) {
        return Err("invalid_target");
    }
    // A blank stands for one value, so the check sees one there.
    let filled = blanks(&saved.query).iter().fold(saved.query.clone(), |query, blank| query.replace(&format!("{{{blank}}}"), "1"));
    checked_log_query(&filled).map_err(|_| if saved.query.is_empty() { "invalid_query" } else { "query_not_allowed" })?;
    Ok(saved)
}

fn row(saved: &SavedQuery) -> Value {
    json!({
        "id": saved.id, "name": saved.name, "about": saved.about, "target": saved.target, "query": saved.query, "hours": saved.hours,
        "blanks": blanks(&saved.query), "by_name": saved.by_name, "created_ms": saved.created_at * 1000,
    })
}

pub(super) async fn api_queries(State(state): State<AppState>) -> Response {
    if !state.db.is_configured() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "postgres_unconfigured");
    }
    match records::listed(&state.db).await {
        Ok(all) => secure_json_response(
            StatusCode::OK,
            json!({ "items": all.iter().map(row).collect::<Vec<_>>(), "most": records::MOST, "can_save": state.db.mutations_allowed() }),
        ),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "queries_not_readable"),
    }
}

/// The person behind a change and what they sent, after every check that a change needs.
async fn who_changes(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    validate_same_origin_write_request(headers).map_err(|code| refusal(StatusCode::FORBIDDEN, code))?;
    let person = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await;
    let person = person.map_err(|(status, code)| refusal(status, code))?;
    if state.db.mutations_allowed() { Ok(person.id) } else { Err(refusal(StatusCode::FORBIDDEN, "db_writes_disabled")) }
}

async fn known(state: &AppState, id: &str) -> Result<SavedQuery, Response> {
    match records::read(&state.db, id).await {
        Ok(Some(saved)) => Ok(saved),
        Ok(None) => Err(refusal(StatusCode::NOT_FOUND, "query_not_found")),
        Err(_) => Err(refusal(StatusCode::SERVICE_UNAVAILABLE, "queries_not_readable")),
    }
}

/// A question names a saved query, so a name stands for one query only.
async fn stored(state: &AppState, saved: SavedQuery, person: &str, status: StatusCode) -> Response {
    let Ok(all) = records::listed(&state.db).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "queries_not_readable");
    };
    if all.iter().any(|other| other.id != saved.id && other.name.to_lowercase() == saved.name.to_lowercase()) {
        return refusal(StatusCode::CONFLICT, "name_taken");
    }
    if all.len() >= records::MOST && !all.iter().any(|other| other.id == saved.id) {
        return refusal(StatusCode::TOO_MANY_REQUESTS, "too_many_queries");
    }
    match records::save(&state.db, &saved, person).await {
        Ok(()) => secure_json_response(status, json!({ "item": row(&saved) })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "query_not_saved"),
    }
}

pub(super) async fn api_query_create(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let signed_in = crate::access_gate::signed_in_principal(&state, &headers).await.unwrap_or_default();
    let blank = SavedQuery {
        id: new_id(),
        hours: 24,
        by_name: signed_in["display_name"].as_str().unwrap_or("").to_string(),
        created_at: i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0),
        ..SavedQuery::default()
    };
    match edited(blank, &body) {
        Ok(saved) => stored(&state, saved, &person, StatusCode::CREATED).await,
        Err(code) => refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

pub(super) async fn api_query_change(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let old = match known(&state, &id).await {
        Ok(old) => old,
        Err(refused) => return refused,
    };
    match edited(old, &body) {
        Ok(saved) => stored(&state, saved, &person, StatusCode::OK).await,
        Err(code) => refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

pub(super) async fn api_query_delete(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let saved = match known(&state, &id).await {
        Ok(saved) => saved,
        Err(refused) => return refused,
    };
    match records::delete(&state.db, &saved, &person).await {
        Ok(()) => secure_json_response(StatusCode::OK, json!({ "deleted": true })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "query_not_saved"),
    }
}

/// Whether the question calls something by this name. A short name needs its quotes, because "오류" is in many questions.
pub(super) fn is_called(name: &str, question: &str) -> bool {
    let (name, question) = (name.to_lowercase(), question.to_lowercase());
    let quoted = ['"', '\'', '`', '“', '”', '‘', '’'].iter().any(|quote| question.contains(&format!("{quote}{name}")));
    quoted || name.split_whitespace().count() > 1 && question.contains(&name)
}

/// The saved queries as the look into Azure gets them, the most likely ones first, and whether the question
/// names one of them, which needs that look.
pub(super) fn for_question(all: &[SavedQuery], question: &str) -> (String, bool) {
    let asked = question.to_lowercase();
    let likely = |saved: &SavedQuery| {
        let words = format!("{} {}", saved.name, saved.about).to_lowercase();
        let hits = words.split_whitespace().filter(|word| word.chars().count() > 1 && asked.contains(*word)).count();
        if is_called(&saved.name, question) { usize::MAX } else { hits }
    };
    let mut sorted: Vec<(usize, &SavedQuery)> = all.iter().map(|saved| (likely(saved), saved)).collect();
    sorted.sort_by_key(|(hits, _)| std::cmp::Reverse(*hits));
    let is_one_named = sorted.first().is_some_and(|(hits, _)| *hits == usize::MAX);
    let mut text = String::new();
    for (hits, saved) in sorted {
        let named = if hits == usize::MAX { " (THE QUESTION NAMES THIS ONE)" } else { "" };
        let one = json!({ "name": saved.name, "about": saved.about, "target": saved.target, "hours": saved.hours, "query": saved.query });
        let line = format!("- {one}{named}\n");
        if text.chars().count() + line.chars().count() > SHOWN_CHARS {
            break;
        }
        text.push_str(&line);
    }
    (if text.is_empty() { text } else { format!("[SAVED QUERIES]\n{text}[END OF SAVED QUERIES]\n") }, is_one_named)
}

/// Without a database, or when it does not answer, the look goes on without them.
pub(super) async fn of_question(state: &AppState, question: &str) -> (String, bool) {
    if !state.db.is_configured() {
        return (String::new(), false);
    }
    for_question(&records::listed(&state.db).await.unwrap_or_default(), question)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(name: &str, query: &str) -> SavedQuery {
        SavedQuery { name: String::from(name), target: String::from("log-a"), query: String::from(query), hours: 24, ..SavedQuery::default() }
    }

    #[test]
    fn a_blank_is_a_word_and_not_a_part_of_kql() {
        assert_eq!(blanks("requests | where name has '{app}' and x > {limit} or y == '{app}'"), ["app", "limit"]);
        assert!(blanks("traces | where message matches regex '[0-9]{3}' | extend d = dynamic({\"a\": 1})").is_empty());
    }

    #[test]
    fn only_a_query_that_may_run_is_saved() {
        let ask = |more: Value| {
            let mut body = json!({ "name": "느린 요청", "target": "log-a", "query": "requests | where name has '{app}' | take {limit}", "hours": 6 });
            body.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
            edited(SavedQuery::default(), &body)
        };
        assert_eq!(ask(json!({})).expect("valid").hours, 6);
        for (more, code) in [
            (json!({ "name": " " }), "invalid_name"),
            (json!({ "target": "" }), "invalid_target"),
            (json!({ "target": "log a; drop" }), "invalid_target"),
            (json!({ "query": "" }), "invalid_query"),
            (json!({ "query": "x".repeat(MAX_QUERY + 1) }), "invalid_query"),
            (json!({ "query": "externaldata(x:string)['h']" }), "query_not_allowed"),
            (json!({ "query": ".drop table requests" }), "query_not_allowed"),
            (json!({ "query": "SigninLogs | take 1" }), "query_not_allowed"),
            (json!({ "hours": 0 }), "invalid_hours"),
            (json!({ "hours": 999 }), "invalid_hours"),
        ] {
            assert_eq!(ask(more.clone()).err(), Some(code), "{more}");
        }
    }

    #[test]
    fn the_query_that_a_question_names_comes_first_and_needs_a_look() {
        let all = [saved("오류", "a"), saved("결제 느린 요청", "b"), saved("디스크", "c")];
        let (text, named) = for_question(&all, "결제 느린 요청 실행해줘");
        assert!(named);
        assert!(text.find("\"b\"") < text.find("\"a\"") && text.contains("NAMES THIS ONE"), "{text}");
        assert!(!for_question(&all, "오류가 몇 건이야?").1, "a short word is no name");
        assert!(for_question(&all, "저장한 쿼리 \"오류\" 실행해줘").1);
        assert_eq!(for_question(&[], "x"), (String::new(), false));
    }

    #[test]
    fn many_long_queries_do_not_fill_the_request() {
        let all: Vec<SavedQuery> = (0..30).map(|n| saved(&format!("쿼리 번호 {n}"), &"x".repeat(1900))).collect();
        let (text, named) = for_question(&all, "쿼리 번호 29 실행");
        assert!(named && text.chars().count() < SHOWN_CHARS + 100 && text.contains("쿼리 번호 29"));
    }
}
