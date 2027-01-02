// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Regular checks: a question that FDAI asks again at a set time. The answers come from the same chat as
//! when the person asks, they stay in one conversation, and the inbox tells about them. A check only reads.
//! A question that asks for a change is refused, and a run never submits a form. A check can also wait for a
//! call of another system instead of a time; see `outside_calls`.

use super::turn_basis::{records_that_differ, TurnBasis};
use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::chat::regular_checks::{self as records, Check, Outcome, Progress, CADENCES, CALLED};
use crate::repos::evidence::report_schedules::{timezone_offset_secs, ALLOWED_TIMEZONES};
use crate::repos::operations::investigations::{first_line, new_id};
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use fdai_domain_core::conversation_grounding::result_change::is_same_text;
use futures_util::StreamExt as _;

/// How many runs one Console carries out at the same time.
const AT_ONCE: usize = 2;
static PLACES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(AT_ONCE);
const LOOK_EVERY: Duration = Duration::from_secs(30);
const RUN_DEADLINE: Duration = Duration::from_secs(600);
const COMPARE_DEADLINE: Duration = Duration::from_secs(60);
/// Two answers and the records that differ have to fit into one request.
const COMPARED_CHARS: usize = 8000;
/// How long a run waits when the chat is busy.
const BUSY: Duration = Duration::from_secs(20);
const MAX_NAME_CHARS: usize = 80;
const MAX_QUESTION_CHARS: usize = 500;
const MAX_RUNS: u64 = 1000;

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

fn now() -> i64 {
    i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0)
}

fn text(body: &Value, field: &str, max: usize) -> Option<String> {
    let text = body[field].as_str()?.trim();
    (!text.is_empty() && text.chars().count() <= max && !text.chars().any(|c| c.is_control() && c != '\n'))
        .then(|| redact_sensitive_text(text))
}

/// `HH:MM`.
fn time_of_day(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute) = (hour.parse::<u8>().ok()?, minute.parse::<u8>().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// A form sends a choice as text.
fn yes(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value.as_str()?.parse().ok())
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())
}

/// The first moment after that day.
fn end_of(date: &str, timezone: &str) -> Option<i64> {
    (date.len() == 10).then(|| parse_rfc3339_epoch_secs(&format!("{date}T00:00:00Z")))?.map(|day| day + 86_400 - timezone_offset_secs(timezone))
}

fn date_of(until: i64, timezone: &str) -> String {
    let (year, month, day, ..) = crate::repos::evidence::report_schedules::epoch_to_utc_parts(until - 1 + timezone_offset_secs(timezone));
    format!("{year:04}-{month:02}-{day:02}")
}

/// Takes what the request names and keeps the rest. Everything a person sets goes through here.
fn edited(mut check: Check, body: &Value, now: i64) -> Result<Check, &'static str> {
    let named = |field: &str| !body[field].is_null();
    if named("name") {
        check.name = text(body, "name", MAX_NAME_CHARS).ok_or("invalid_name")?;
    }
    if named("question") {
        check.question = text(body, "question", MAX_QUESTION_CHARS).ok_or("invalid_question")?;
    }
    if named("lang") {
        check.lang = String::from(if body["lang"] == "en" { "en" } else { "ko" });
    }
    if named("cadence") {
        let cadence = CADENCES.into_iter().find(|known| body["cadence"] == *known).ok_or("invalid_cadence")?;
        check.cadence = cadence.to_string();
    }
    if named("weekday") {
        check.weekday = number(&body["weekday"]).filter(|day| *day < 7).and_then(|day| u8::try_from(day).ok()).ok_or("invalid_weekday")?;
    }
    if named("day_of_month") {
        check.day_of_month =
            number(&body["day_of_month"]).filter(|day| (1..=28).contains(day)).and_then(|day| u8::try_from(day).ok()).ok_or("invalid_day_of_month")?;
    }
    if named("at") {
        (check.hour, check.minute) = body["at"].as_str().and_then(time_of_day).ok_or("invalid_time")?;
    }
    if named("hour") || named("minute") {
        let part = |field: &str, most: u64| number(&body[field]).filter(|n| *n <= most).and_then(|n| u8::try_from(n).ok()).ok_or("invalid_time");
        (check.hour, check.minute) = (part("hour", 23)?, part("minute", 59)?);
    }
    if named("timezone") {
        let zone = ALLOWED_TIMEZONES.into_iter().find(|known| body["timezone"] == *known).ok_or("invalid_timezone")?;
        check.timezone = zone.to_string();
    }
    if named("only_changes") {
        check.only_changes = yes(&body["only_changes"]).ok_or("invalid_only_changes")?;
    }
    if named("until") {
        check.until = match body["until"].as_str().ok_or("invalid_end")? {
            "" => 0,
            date => end_of(date, &check.timezone).ok_or("invalid_end")?,
        };
        if check.until > 0 && check.until <= now {
            return Err("end_in_the_past");
        }
    }
    if named("max_runs") {
        let runs = number(&body["max_runs"]).filter(|runs| *runs <= MAX_RUNS).ok_or("invalid_runs")?;
        check.max_runs = u32::try_from(runs).unwrap_or(0);
    }
    if check.cadence == CALLED {
        // Each call is about something else, so there is nothing to compare.
        check.only_changes = false;
    }
    if named("enabled") {
        check.enabled = yes(&body["enabled"]).ok_or("invalid_enabled")?;
    }
    if check.question.is_empty() {
        return Err("invalid_question");
    }
    if check.name.is_empty() {
        check.name = check.question.chars().take(MAX_NAME_CHARS).collect();
    }
    if detect_mutation_intent(&check.question) {
        return Err("check_only_reads");
    }
    Ok(check)
}

/// Whether the change makes another time or another end.
fn has_other_times(old: &Check, new: &Check) -> bool {
    let times = |c: &Check| (c.cadence.clone(), c.weekday, c.day_of_month, c.hour, c.minute, c.timezone.clone(), c.until, c.max_runs);
    times(old) != times(new) || (new.enabled && !old.enabled)
}

fn row(check: &Check, progress: &Progress, now: i64) -> Value {
    let at = |seconds: i64| if seconds > 0 { json!(seconds * 1000) } else { Value::Null };
    let is_on = check.enabled && progress.paused.is_empty();
    json!({
        "id": check.id, "name": check.name, "question": check.question, "lang": check.lang,
        "cadence": check.cadence, "weekday": check.weekday, "day_of_month": check.day_of_month.max(1),
        "at": format!("{:02}:{:02}", check.hour, check.minute), "timezone": check.timezone,
        "only_changes": check.only_changes,
        "until": if check.until > 0 { date_of(check.until, &check.timezone) } else { String::new() },
        "max_runs": check.max_runs, "done": progress.done,
        "enabled": is_on, "paused": progress.paused, "paused_ms": at(progress.paused_at),
        "next_run_ms": if is_on { at(progress.next_run) } else { Value::Null },
        "running": progress.is_running(now), "running_ms": at(progress.running_since),
        "session_id": check.session_id(),
        "address": (check.cadence == CALLED).then(|| super::outside_calls::address_of(check)),
        "runs": progress.runs.iter().map(|run| json!({
            "at_ms": at(run.at), "ended_ms": at(run.ended_at), "by_hand": run.by_hand, "status": run.status,
            "summary": run.summary, "reason": run.reason,
        })).collect::<Vec<_>>(),
    })
}

pub(super) async fn api_checks(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !state.db.is_configured() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "postgres_unconfigured");
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let Ok(checks) = records::listed(&state.db, &viewer).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "checks_not_readable");
    };
    let now = now();
    records::note_seen(&state.db, &checks, now).await;
    secure_json_response(
        StatusCode::OK,
        json!({
            "items": checks.iter().map(|(check, progress)| row(check, progress, now)).collect::<Vec<_>>(),
            "most": records::PER_PERSON, "timezones": ALLOWED_TIMEZONES, "can_save": state.db.mutations_allowed(),
        }),
    )
}

/// The person behind a change, after every check that a change needs.
async fn who_changes(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    if let Err(code) = validate_same_origin_write_request(headers) {
        return Err(refusal(StatusCode::FORBIDDEN, code));
    }
    let person = verify_mutation_actor(headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await;
    let person = person.map_err(|(status, code)| refusal(status, code))?;
    if state.db.mutations_allowed() { Ok(person.id) } else { Err(refusal(StatusCode::FORBIDDEN, "db_writes_disabled")) }
}

/// Somebody else's check looks the same as one that does not exist.
async fn own_check(state: &AppState, headers: &HeaderMap, id: &str) -> Result<(Check, Progress), Response> {
    let viewer = private_data_viewer(state, headers).await;
    match records::read(&state.db, id).await {
        Ok(Some(found)) if viewer.may_access(&found.0.owner) => Ok(found),
        Ok(_) => Err(refusal(StatusCode::NOT_FOUND, "check_not_found")),
        Err(_) => Err(refusal(StatusCode::SERVICE_UNAVAILABLE, "checks_not_readable")),
    }
}

fn not_saved() -> Response {
    refusal(StatusCode::SERVICE_UNAVAILABLE, "check_not_saved")
}

pub(super) async fn api_check_create(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let viewer = private_data_viewer(&state, &headers).await;
    let Ok((own, all)) = records::counts(&state.db, viewer.owner_id()).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "checks_not_readable");
    };
    if own >= records::PER_PERSON || all >= records::IN_TOTAL {
        return refusal(StatusCode::TOO_MANY_REQUESTS, "too_many_checks");
    }
    let signed_in = crate::access_gate::signed_in_principal(&state, &headers).await.unwrap_or_default();
    let name_of = |field: &str| signed_in[field].as_str().unwrap_or("").to_string();
    let now = now();
    let blank = Check {
        id: new_id(),
        owner: viewer.owner_id().to_string(),
        owner_email: name_of("username"),
        owner_name: name_of("display_name"),
        lang: String::from("ko"),
        cadence: String::from("daily"),
        weekday: 1,
        day_of_month: 1,
        hour: 9,
        timezone: String::from("Asia/Seoul"),
        enabled: true,
        created_at: now,
        ..Check::default()
    };
    let check = match edited(blank, &body, now) {
        Ok(check) => check,
        Err(code) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let progress = Progress::fresh(&check, now, Progress::default());
    if records::save(&state.db, &check, &person).await.is_err() || records::save_progress(&state.db, &check.id, &progress).await.is_err() {
        return not_saved();
    }
    secure_json_response(StatusCode::CREATED, json!({ "item": row(&check, &progress, now) }))
}

pub(super) async fn api_check_change(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    };
    let (old, mut progress) = match own_check(&state, &headers, &id).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let now = now();
    // A check that FDAI stopped is off for the person, so switching it on is a change.
    let shown = Check { enabled: old.enabled && progress.paused.is_empty(), ..old.clone() };
    let check = match edited(shown.clone(), &body, now) {
        Ok(check) => check,
        Err(code) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    if has_other_times(&shown, &check) {
        progress = Progress::fresh(&check, now, progress);
    }
    if old.question != check.question {
        // The answer to another question is nothing to compare with.
        progress.forget_answer();
    }
    if records::save(&state.db, &check, &person).await.is_err() || records::save_progress(&state.db, &check.id, &progress).await.is_err() {
        return not_saved();
    }
    secure_json_response(StatusCode::OK, json!({ "item": row(&check, &progress, now) }))
}

pub(super) async fn api_check_delete(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let (check, _) = match own_check(&state, &headers, &id).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if records::delete(&state.db, &check, &person).await.is_err() {
        return not_saved();
    }
    secure_json_response(StatusCode::OK, json!({ "deleted": true }))
}

pub(super) async fn api_check_run(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(refused) = who_changes(&state, &headers).await {
        return refused;
    }
    let (check, before) = match own_check(&state, &headers, &id).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    match records::claim(&state.db, &check, &before, true, now()).await {
        Ok(true) => {}
        Ok(false) => return refusal(StatusCode::CONFLICT, "check_already_running"),
        Err(_) => return not_saved(),
    }
    tokio::spawn(async move {
        let Ok(_place) = PLACES.acquire().await else { return };
        let outcome = tokio::time::timeout(RUN_DEADLINE, outcome_of(&state, &store, &check, &before)).await;
        write_down(&state.db, &check, &before, true, outcome.unwrap_or(Outcome::Failed("time_limit"))).await;
    });
    secure_json_response(StatusCode::ACCEPTED, json!({ "started": true }))
}

/// The question as the chat gets it.
fn chat_question(check: &Check) -> Value {
    json!({ "message": check.question, "session_id": check.session_id(), "locale": check.lang, "include_visuals": false })
}

/// The chat asks on behalf of the person who set the check up, with the least role. Nobody is signed in.
fn asker(check: &Check, plan_again: Option<Value>) -> Asker {
    let principal = json!({
        "subject_id": check.owner, "username": check.owner_email, "display_name": check.owner_name, "roles": ["Reader"],
    });
    Asker {
        viewer: PrivateDataViewer::of_record(&check.owner),
        auth: SafeAuthHeaders { repeated: true, ..SafeAuthHeaders::default() },
        principal: (!check.owner.is_empty()).then_some(principal),
        from_scratch: true,
        plan_again,
        trial_procedures: None,
    }
}

/// What the chat answered, or why that is no result.
fn result_of(status: StatusCode, answer: &Value) -> Result<String, &'static str> {
    let text = answer["answer"].as_str().unwrap_or("").trim();
    if status != StatusCode::OK || text.is_empty() {
        return Err("chat_did_not_answer");
    }
    if answer["verification"]["reason_code"] == NO_MODEL_ANSWER_REASON {
        return Err("no_model");
    }
    if answer["surfaces"].as_array().into_iter().flatten().any(|surface| surface["kind"] == "order") {
        return Err("asks_for_a_change");
    }
    Ok(text.to_string())
}

/// The answer as text, as the chat gave it, and what it rests on. A person who asks right now comes first.
pub(super) async fn ask_when_free(state: &AppState, store: &SharedChatStore, asker: impl Fn() -> Asker, question: &Value) -> Result<(String, Value, TurnBasis), &'static str> {
    loop {
        if let Some(_lease) = StreamLeaseGuard::try_acquire(MAX_CONCURRENT_CHAT_STREAMS) {
            let answer = answer_in_one_piece(state, store, asker(), question).await;
            let status = answer.status();
            let basis = answer.extensions().get::<TurnBasis>().cloned().unwrap_or_default();
            let body = to_bytes(answer.into_body(), 4 * 1024 * 1024).await.unwrap_or_default();
            let answer = serde_json::from_slice(&body).unwrap_or(Value::Null);
            return result_of(status, &answer).map(|text| (text, answer, basis));
        }
        tokio::time::sleep(BUSY).await;
    }
}

async fn asked(state: &AppState, store: &SharedChatStore, check: &Check, plan: &Value) -> Result<(String, TurnBasis), &'static str> {
    let asker = || asker(check, Some(plan.clone()).filter(|plan| !plan.is_null()));
    ask_when_free(state, store, asker, &chat_question(check)).await.map(|(text, _, basis)| (text, basis))
}

/// A run that another system started.
pub(super) struct Asked {
    pub(super) check: Check,
    pub(super) before: Progress,
    /// What the system sent. The answer uses it like an attached file.
    pub(super) sent: Option<String>,
}

pub(super) async fn run_called(state: &AppState, store: &SharedChatStore, Asked { check, before, sent }: Asked) {
    let Ok(_place) = PLACES.acquire().await else { return };
    let work = async {
        let mut question = chat_question(&check);
        if let Some(sent) = sent {
            let viewer = PrivateDataViewer::of_record(&check.owner);
            let Some(token) = super::chat_attachment_together::keep_text(state, &viewer, "request.txt", &sent).await else { return Outcome::Failed("chat_did_not_answer") };
            question["attachment_analysis_token"] = token.into();
        }
        match ask_when_free(state, store, || asker(&check, None), &question).await {
            Ok((answer, _, _)) => Outcome::Answered { summary: first_line(&answer), answer, status: "answered", plan: Value::Null, records: Vec::new() },
            Err(reason) => Outcome::Failed(reason),
        }
    };
    let outcome = tokio::time::timeout(RUN_DEADLINE, work).await;
    write_down(&state.db, &check, &before, false, outcome.unwrap_or(Outcome::Failed("time_limit"))).await;
}

/// The key that the other system signs with. `{"renew": true}` makes the old one useless.
pub(super) async fn api_check_key(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    let person = match who_changes(&state, &headers).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let (mut check, _) = match own_check(&state, &headers, &id).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if check.cadence != CALLED {
        return refusal(StatusCode::CONFLICT, "check_has_no_address");
    }
    if serde_json::from_slice::<Value>(&body).is_ok_and(|body| body["renew"] == true) {
        check.key_no = check.key_no.wrapping_add(1);
        if records::save(&state.db, &check, &person).await.is_err() {
            return not_saved();
        }
    }
    match super::outside_calls::key_of(&check) {
        Some(key) => secure_json_response(StatusCode::OK, json!({ "key": key, "address": super::outside_calls::address_of(&check) })),
        None => refusal(StatusCode::CONFLICT, "no_signing_secret"),
    }
}

async fn outcome_of(state: &AppState, store: &SharedChatStore, check: &Check, before: &Progress) -> Outcome {
    let (answer, TurnBasis { plan, records }) = match asked(state, store, check, &before.last_plan).await {
        Ok(answered) => answered,
        Err(reason) => return Outcome::Failed(reason),
    };
    let summary = first_line(&answer);
    if before.last_answer.is_empty() {
        return Outcome::Answered { answer, summary, status: "first", plan, records };
    }
    let differ = records_that_differ(&before.last_records, &records);
    if is_same_text(&before.last_answer, &answer) || differ == Some((String::new(), String::new())) {
        return Outcome::Answered { answer, summary, status: "same", plan, records };
    }
    let short = |text: &str| text.chars().take(COMPARED_CHARS).collect::<String>();
    let mut ask = json!({ "question": check.question, "before": short(&before.last_answer), "after": short(&answer), "english": check.lang == "en" });
    if let Some((gone, new)) = differ {
        ask["gone"] = gone.into();
        ask["new"] = new.into();
    }
    let auth = asker(check, None).auth;
    let compared = post_to_operator(&state.upstream, &auth, "/chat/result-change", &ask, COMPARE_DEADLINE).await.unwrap_or(Value::Null);
    count_reading(&state.db, &check.session_id(), "chat.result_change", &compared).await;
    let (status, summary) = difference(&compared, summary);
    Outcome::Answered { answer, summary, status, plan, records }
}

/// A reading beside the answers belongs to no question, so its usage goes to the conversation of the check.
pub(super) async fn count_reading(db: &crate::db::DbHandle, session: &str, what: &str, compared: &Value) {
    let tokens = |key: &str| compared["usage"][key].as_u64();
    let (Some(model), Some(input), Some(output)) = (compared["model"].as_str(), tokens("input_tokens"), tokens("output_tokens")) else { return };
    let call = (what.to_string(), model.to_string(), input, output);
    if let Err(reason) = db.insert_chat_llm_usage(session, "auto", &[call]).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=the id is generated, and line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] model usage of {} was not recorded: {}", session.escape_debug(), reason.escape_debug());
    }
}

/// Without a comparison the result counts as changed, so that nothing is kept back by mistake.
fn difference(compared: &Value, summary: String) -> (&'static str, String) {
    if compared["available"] == true && compared["changed"] == false {
        return ("same", summary);
    }
    let what = compared["what"].as_str().map(str::trim).filter(|what| !what.is_empty() && compared["available"] == true);
    ("changed", what.map_or(summary, |what| what.replace("**", "").replace('`', "")))
}

/// The person can have changed or deleted the check meanwhile, so the newest record gets the result.
async fn write_down(db: &crate::db::DbHandle, check: &Check, before: &Progress, by_hand: bool, outcome: Outcome) {
    let saved = async {
        let Some((newest, mut progress)) = records::read(db, &check.id).await? else { return Ok(()) };
        if before.running_since > 0 {
            progress.interrupted(before.running_since);
        }
        let same_question = newest.question == check.question;
        progress.ended(&newest, by_hand, outcome, now());
        if !same_question {
            progress.forget_answer();
        }
        records::save_progress(db, &check.id, &progress).await
    };
    if let Err(reason) = saved.await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] the result of a regular check was not saved: {}", reason.escape_debug());
    }
}

/// Whether the person of this check may still ask.
pub(super) fn may_ask(state: &AppState, check: &Check) -> bool {
    let names = [check.owner.as_str(), check.owner_email.as_str()].map(str::to_lowercase);
    let names: Vec<&str> = names.iter().map(String::as_str).filter(|name| !name.is_empty()).collect();
    // A check from before this Console had a sign-in belongs to nobody, so it must not read for anybody.
    let has_person = !check.owner.is_empty() || !crate::access_gate::is_console_access_gate_enforced(state);
    has_person && fdai_http_runtime::access_limits::chat_allows(&names, fdai_http_runtime::OperatorRole::Reader)
}

/// One run on schedule.
async fn run_due(state: &AppState, store: &SharedChatStore, check: Check, before: Progress) {
    if let Some(reason) = before.must_stop(may_ask(state, &check), now()) {
        if let Err(error) = records::stop(&state.db, &check, before, reason, now()).await {
            // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
            eprintln!("[fdai-console] a regular check was not stopped: {}", error.escape_debug());
        }
        return;
    }
    let Ok(_place) = PLACES.acquire().await else { return };
    if !matches!(records::claim(&state.db, &check, &before, false, now()).await, Ok(true)) {
        return;
    }
    let outcome = tokio::time::timeout(RUN_DEADLINE, outcome_of(state, store, &check, &before)).await;
    write_down(&state.db, &check, &before, false, outcome.unwrap_or(Outcome::Failed("time_limit"))).await;
}

/// Looks for checks whose time has come. With several Consoles one of them does.
pub fn spawn_regular_checks(state: AppState) {
    // The conversations of the checks are read from the database before every use, as with a second Console.
    let store: SharedChatStore = Arc::new(RwLock::new(ChatMemoryStore::default()));
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !state.db.is_configured() || !state.db.mutations_allowed() || !crate::shared_work::is_mine() {
                continue;
            }
            match records::due(&state.db, now()).await {
                Ok(due) => {
                    let (state, store) = (&state, &store);
                    stream::iter(due).for_each_concurrent(AT_ONCE, |(check, before)| run_due(state, store, check, before)).await;
                }
                // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
                Err(reason) => eprintln!("[fdai-console] the regular checks were not read: {}", reason.escape_debug()),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-18 08:30 in Seoul.
    const NOW: i64 = 1_797_550_200;

    fn blank() -> Check {
        Check { timezone: String::from("Asia/Seoul"), cadence: String::from("daily"), ..Check::default() }
    }

    #[test]
    fn a_form_and_the_page_set_the_same_things() {
        let form = json!({ "question": " 백업이 실패한 리소스가 있어? ", "cadence": "weekdays", "at": "08:30", "only_changes": "true", "max_runs": "3", "until": "2026-12-31" });
        let check = edited(blank(), &form, NOW).expect("valid");
        assert_eq!((check.question.as_str(), check.name.as_str()), ("백업이 실패한 리소스가 있어?", "백업이 실패한 리소스가 있어?"));
        assert_eq!((check.hour, check.minute, check.only_changes, check.max_runs), (8, 30, true, 3));
        assert_eq!(date_of(check.until, "Asia/Seoul"), "2026-12-31");
        let open = edited(check.clone(), &json!({ "until": "", "only_changes": false }), NOW).expect("valid");
        assert_eq!((open.until, open.only_changes, open.hour), (0, false, 8), "the rest stays");
    }

    #[test]
    fn a_wrong_value_and_a_request_for_a_change_are_refused() {
        let asked = |more: Value| {
            let mut body = json!({ "question": "새 경고가 있어?" });
            body.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
            edited(blank(), &body, NOW).err()
        };
        assert_eq!(asked(json!({})), None);
        for (more, code) in [
            (json!({ "question": "" }), "invalid_question"),
            (json!({ "question": "x".repeat(501) }), "invalid_question"),
            (json!({ "question": "vm-1 가상 머신을 삭제해줘" }), "check_only_reads"),
            (json!({ "cadence": "every second" }), "invalid_cadence"),
            (json!({ "at": "24:00" }), "invalid_time"),
            (json!({ "weekday": 7 }), "invalid_weekday"),
            (json!({ "day_of_month": 31 }), "invalid_day_of_month"),
            (json!({ "timezone": "Mars" }), "invalid_timezone"),
            (json!({ "until": "2026-12-01" }), "end_in_the_past"),
            (json!({ "until": "soon" }), "invalid_end"),
            (json!({ "max_runs": 5000 }), "invalid_runs"),
        ] {
            assert_eq!(asked(more.clone()), Some(code), "{more}");
        }
    }

    #[test]
    fn a_check_that_waits_for_a_call_has_an_address_and_no_time() {
        let check = edited(blank(), &json!({ "question": "왜 느려졌어?", "cadence": "called", "only_changes": true }), NOW).expect("valid");
        assert!(!check.only_changes && check.next_after(NOW) == 0);
        let shown = row(&Check { enabled: true, ..check.clone() }, &Progress::fresh(&check, NOW, Progress::default()), NOW);
        assert_eq!((shown["next_run_ms"].clone(), shown["enabled"].clone()), (Value::Null, json!(true)));
        assert!(shown["address"].as_str().is_some_and(|address| address.starts_with("/api/v1/outside-calls?check=")));
        assert_eq!(row(&blank(), &Progress::default(), NOW)["address"], Value::Null);
    }

    #[test]
    fn another_name_keeps_the_time_and_switching_on_makes_a_new_one() {
        let on = Check { enabled: true, ..blank() };
        assert!(!has_other_times(&on, &Check { name: String::from("n"), only_changes: true, ..on.clone() }));
        assert!(!has_other_times(&on, &Check { enabled: false, ..on.clone() }));
        assert!(has_other_times(&Check { enabled: false, ..on.clone() }, &on));
        assert!(has_other_times(&on, &Check { minute: 5, ..on.clone() }));
    }

    #[test]
    fn a_form_and_an_answer_without_a_model_are_no_result() {
        let ok = StatusCode::OK;
        assert_eq!(result_of(ok, &json!({ "answer": " fine ", "surfaces": [{ "kind": "table" }] })), Ok(String::from("fine")));
        assert_eq!(result_of(ok, &json!({ "answer": "" })), Err("chat_did_not_answer"));
        assert_eq!(result_of(StatusCode::BAD_GATEWAY, &json!({ "answer": "x" })), Err("chat_did_not_answer"));
        assert_eq!(result_of(ok, &json!({ "answer": "x", "verification": { "reason_code": NO_MODEL_ANSWER_REASON } })), Err("no_model"));
        assert_eq!(result_of(ok, &json!({ "answer": "x", "surfaces": [{ "kind": "order" }] })), Err("asks_for_a_change"));
    }

    #[test]
    fn without_a_comparison_the_person_is_told() {
        let summary = || String::from("s");
        assert_eq!(difference(&Value::Null, summary()), ("changed", summary()));
        assert_eq!(difference(&json!({ "available": false, "changed": false }), summary()), ("changed", summary()));
        assert_eq!(difference(&json!({ "available": true, "changed": false }), summary()), ("same", summary()));
        assert_eq!(difference(&json!({ "available": true, "changed": true, "what": "two more" }), summary()), ("changed", String::from("two more")));
    }

    #[test]
    fn a_run_asks_for_its_person_with_the_least_role() {
        let check = Check { id: "a".repeat(32), owner: String::from("ann"), question: String::from("q"), lang: String::from("en"), ..blank() };
        let who = asker(&check, None);
        assert_eq!(who.viewer.owner_id(), "ann");
        assert!(!who.viewer.is_owner_role() && who.auth.repeated && who.from_scratch);
        assert_eq!(who.principal.expect("person")["roles"], json!(["Reader"]));
        assert!(crate::repos::chat::is_safe_chat_session_key(chat_question(&check)["session_id"].as_str().expect("session")));
        // A Console without a sign-in has one person who owns everything.
        assert!(asker(&blank(), None).viewer.is_owner_role());
    }
}
