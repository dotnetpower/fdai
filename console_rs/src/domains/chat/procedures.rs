// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Team procedures: people write down how they work a kind of fault, and FDAI follows it when a question or
//! an incident fits. It is guidance for reading and for the advice of the answer. It never gives a right.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::chat::procedures::{self as records, Procedure, MOST, SEVERITIES};
use crate::repos::chat::LookupResult;
use crate::repos::operations::investigations::new_id;

pub(super) const SOURCE: &str = "procedure";
const MAX_NAME: usize = 80;
const MAX_STEPS: usize = 3000;
const MAX_ENTRIES: usize = 10;
const MAX_ENTRY: usize = 80;
/// More would fill the request, and they would contradict each other.
const FOLLOWED: usize = 3;
const SHOWN_PAST: usize = 20;
const RULE: &str = "How this team works this kind of question, written by its people. Follow its steps in their order as far as they only read, and say what each one showed. Advise its changes and do not say that they were done: each needs its own request and approval. Where a step does not fit what was found, say why and go on. When a step asks for something that was not read, say so.";

pub(super) fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

/// Short entries without doubles. `None` when one is too long or there are too many.
fn entries(value: &Value) -> Option<Vec<String>> {
    let mut all: Vec<String> = Vec::new();
    for one in value.as_array()? {
        let one = one.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > MAX_ENTRY || one.chars().any(char::is_control) {
            return None;
        }
        if !one.is_empty() && !all.iter().any(|known| known.to_lowercase() == one.to_lowercase()) {
            all.push(one);
        }
    }
    (all.len() <= MAX_ENTRIES).then_some(all)
}

pub(super) fn edited(mut one: Procedure, body: &Value) -> Result<Procedure, &'static str> {
    let text = |field: &str, most: usize| {
        let text = body[field].as_str()?.trim();
        (text.chars().count() <= most && !text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))).then(|| redact_sensitive_text(text))
    };
    let named = |field: &str| !body[field].is_null();
    if named("name") {
        one.name = text("name", MAX_NAME).ok_or("invalid_name")?.replace(['\n', '\r', '"'], " ");
    }
    if named("steps") {
        one.steps = text("steps", MAX_STEPS).ok_or("invalid_steps")?;
    }
    if named("words") {
        one.words = entries(&body["words"]).filter(|all| all.iter().all(|word| word.chars().count() > 1)).ok_or("invalid_words")?;
    }
    if named("resources") {
        let is_pattern = |one: &String| one.chars().all(|c| c.is_ascii_alphanumeric() || "-_.()*".contains(c)) && one.chars().filter(|c| *c != '*').count() > 1;
        one.resources = entries(&body["resources"]).filter(|all| all.iter().all(is_pattern)).ok_or("invalid_resources")?;
    }
    if named("severities") {
        let asked = entries(&body["severities"]).ok_or("invalid_severities")?;
        one.severities = SEVERITIES.iter().filter(|known| asked.iter().any(|one| one == *known)).map(|known| (*known).to_string()).collect();
        if one.severities.len() != asked.len() {
            return Err("invalid_severities");
        }
    }
    one.on = body["on"].as_bool().unwrap_or(one.on);
    one.incidents = body["incidents"].as_bool().unwrap_or(one.incidents);
    if one.name.trim().is_empty() {
        return Err("invalid_name");
    }
    if one.steps.is_empty() {
        return Err("invalid_steps");
    }
    if one.incidents && one.severities.is_empty() {
        return Err("invalid_severities");
    }
    if one.incidents && one.words.is_empty() && one.resources.is_empty() {
        return Err("fits_everything");
    }
    Ok(one)
}

fn row(one: &Procedure) -> Value {
    json!({
        "id": one.id, "name": one.name, "words": one.words, "resources": one.resources, "steps": one.steps, "on": one.on, "incidents": one.incidents,
        "severities": one.severities, "by_name": one.by_name, "created_ms": one.created_at * 1000,
    })
}

pub(super) async fn api_procedures(State(state): State<AppState>) -> Response {
    if !state.db.is_configured() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "postgres_unconfigured");
    }
    match tokio::join!(records::listed(&state.db), crate::repos::operations::incident_studies::settings(&state.db)) {
        (Ok(all), studies) => secure_json_response(StatusCode::OK, json!({
            "items": all.iter().map(row).collect::<Vec<_>>(), "most": MOST, "can_save": state.db.mutations_allowed(),
            // Without the studies no incident begins anything.
            "studies_on": studies.is_ok_and(|settings| settings.on),
        })),
        _ => refusal(StatusCode::SERVICE_UNAVAILABLE, "procedures_not_readable"),
    }
}

/// Which incidents of the last days the sent fields would have caught, also before they are saved.
pub(super) async fn api_procedure_past(State(state): State<AppState>, body: Bytes) -> Response {
    let Ok(mut body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    if !body.is_object() {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    }
    // Only the conditions matter here.
    (body["name"], body["steps"]) = (json!("x"), json!("x"));
    let one = match edited(Procedure::default(), &body) {
        Ok(one) => one,
        Err(code) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let Ok(past) = records::past_incidents(&state.db).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "incidents_not_readable");
    };
    let fitting: Vec<&records::Past> = past.iter().filter(|past| one.fits_incident(&past.title, &past.resource, &past.severity)).collect();
    let items: Vec<Value> = fitting.iter().take(SHOWN_PAST).map(|past| json!({
        "incident": past.incident, "number": past.number, "title": past.title, "resource": past.resource, "severity": past.severity, "opened_at": past.opened_at,
    })).collect();
    secure_json_response(StatusCode::OK, json!({ "days": records::PAST_DAYS, "looked_at": past.len(), "count": fitting.len(), "items": items }))
}

/// The person behind a change, after every check that a change needs.
pub(super) async fn who_changes(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    validate_same_origin_write_request(headers).map_err(|code| refusal(StatusCode::FORBIDDEN, code))?;
    let person = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await;
    let person = person.map_err(|(status, code)| refusal(status, code))?;
    if state.db.mutations_allowed() { Ok(person.id) } else { Err(refusal(StatusCode::FORBIDDEN, "db_writes_disabled")) }
}

pub(super) async fn known(state: &AppState, id: &str) -> Result<Procedure, Response> {
    match records::read(&state.db, id).await {
        Ok(Some(one)) => Ok(one),
        Ok(None) => Err(refusal(StatusCode::NOT_FOUND, "procedure_not_found")),
        Err(_) => Err(refusal(StatusCode::SERVICE_UNAVAILABLE, "procedures_not_readable")),
    }
}

/// A question calls a procedure by its name, so a name stands for one only.
async fn stored(state: &AppState, one: Procedure, person: &str, status: StatusCode) -> Response {
    let Ok(all) = records::listed(&state.db).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "procedures_not_readable");
    };
    if all.iter().any(|other| other.id != one.id && other.name.to_lowercase() == one.name.to_lowercase()) {
        return refusal(StatusCode::CONFLICT, "name_taken");
    }
    if all.len() >= MOST && !all.iter().any(|other| other.id == one.id) {
        return refusal(StatusCode::TOO_MANY_REQUESTS, "too_many_procedures");
    }
    match records::save(&state.db, &one, person).await {
        Ok(()) => secure_json_response(status, json!({ "item": row(&one) })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "procedure_not_saved"),
    }
}

pub(super) async fn api_procedure_create(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let signed_in = crate::access_gate::signed_in_principal(&state, &headers).await.unwrap_or_default();
    let blank = Procedure {
        id: new_id(),
        on: true,
        by_name: signed_in["display_name"].as_str().unwrap_or("").to_string(),
        created_at: i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0),
        ..Procedure::default()
    };
    match edited(blank, &body) {
        Ok(one) => stored(&state, one, &person, StatusCode::CREATED).await,
        Err(code) => refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

pub(super) async fn api_procedure_change(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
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
        Ok(one) => stored(&state, one, &person, StatusCode::OK).await,
        Err(code) => refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

pub(super) async fn api_procedure_delete(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let one = match known(&state, &id).await {
        Ok(one) => one,
        Err(refused) => return refused,
    };
    match records::delete(&state.db, &one, &person).await {
        Ok(()) => secure_json_response(StatusCode::OK, json!({ "deleted": true })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "procedure_not_saved"),
    }
}

/// Names of resources in a question, as far as the plan did not find them.
pub(super) fn names_in(question: &str) -> Vec<String> {
    question.split(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c))).map(|word| word.trim_matches(['.', '-'])).filter(|word| word.len() > 2).map(String::from).collect()
}

/// The procedures to follow: those that the question calls by name, and otherwise those that fit it.
fn fitting<'a>(all: &'a [Procedure], question: &str, names: &[String]) -> Vec<&'a Procedure> {
    let called: Vec<&Procedure> = all.iter().filter(|one| saved_queries::is_called(&one.name, question)).collect();
    if !called.is_empty() {
        return called.into_iter().take(FOLLOWED).collect();
    }
    let names = [names, &names_in(question)].concat();
    all.iter().filter(|one| one.fits_question(question, &names)).take(FOLLOWED).collect()
}

fn record(one: &Procedure) -> LookupResult {
    LookupResult {
        source: String::from(SOURCE),
        what: one.name.clone(),
        total: Some(1),
        listed: 1,
        lines: [RULE].into_iter().chain(one.steps.lines()).map(String::from).collect(),
        ..LookupResult::default()
    }
}

/// Without a database, or when it does not answer, the question goes on without them. A trial brings its own.
pub(super) async fn of_question(state: &AppState, question: &str, names: &[String], trial: Option<&[Procedure]>) -> Vec<LookupResult> {
    if let Some(trial) = trial {
        return trial.iter().map(record).collect();
    }
    if !state.db.is_configured() {
        return Vec::new();
    }
    fitting(&records::listed(&state.db).await.unwrap_or_default(), question, names).into_iter().map(record).collect()
}

/// The names of the procedures that an incident calls.
pub(super) async fn of_incident(state: &AppState, title: &str, resource: &str, severity: &str) -> Vec<String> {
    let all = records::listed(&state.db).await.unwrap_or_default();
    all.iter().filter(|one| one.begins_for(title, resource, severity)).take(FOLLOWED).map(|one| one.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(more: Value) -> Result<Procedure, &'static str> {
        let mut body = json!({ "name": "결제 지연", "words": ["느림", " 느림 ", "timeout"], "resources": ["web-*"], "steps": "1. 오류 로그\n2. DB", "incidents": true, "severities": ["low", "high"] });
        body.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
        edited(Procedure::default(), &body)
    }

    #[test]
    fn a_procedure_needs_a_name_steps_and_something_to_fit() {
        let one = valid(json!({})).expect("valid");
        assert_eq!((one.words, one.severities), (vec![String::from("느림"), String::from("timeout")], vec![String::from("high"), String::from("low")]));
        for (more, code) in [
            (json!({ "name": "\"\"" }), "invalid_name"),
            (json!({ "steps": " " }), "invalid_steps"),
            (json!({ "steps": "x".repeat(MAX_STEPS + 1) }), "invalid_steps"),
            (json!({ "words": ["a"] }), "invalid_words"),
            (json!({ "words": "느림" }), "invalid_words"),
            (json!({ "words": (0..11).map(|n| format!("word {n}")).collect::<Vec<_>>() }), "invalid_words"),
            (json!({ "resources": ["*"] }), "invalid_resources"),
            (json!({ "resources": ["a b"] }), "invalid_resources"),
            (json!({ "severities": ["huge"] }), "invalid_severities"),
            (json!({ "severities": [] }), "invalid_severities"),
            (json!({ "words": [], "resources": [] }), "fits_everything"),
        ] {
            assert_eq!(valid(more.clone()).err(), Some(code), "{more}");
        }
        assert!(valid(json!({ "words": [], "resources": [], "incidents": false })).is_ok(), "its name still calls it");
        assert!(!valid(json!({ "steps": "password=hunter2abc" })).expect("valid").steps.contains("hunter2abc"));
    }

    #[test]
    fn a_called_procedure_goes_before_those_that_fit_even_when_it_is_off() {
        let all = [Procedure { on: true, ..valid(json!({})).expect("valid") }, Procedure { on: false, name: String::from("디스크 정리"), ..Procedure::default() }];
        let names = |question: &str| fitting(&all, question, &[]).iter().map(|one| one.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("web-shop이 왜 느림?"), ["결제 지연"]);
        assert_eq!(names("팀 절차 \"디스크 정리\"대로 web-shop이 왜 느림?"), ["디스크 정리"]);
        assert!(names("db-shop이 왜 느림?").is_empty() && names("web-shop 비용은?").is_empty());
        let record = record(&all[0]);
        assert!(record.what == "결제 지연" && record.lines[1] == "1. 오류 로그" && record.lines[0].contains("approval"));
    }
}
