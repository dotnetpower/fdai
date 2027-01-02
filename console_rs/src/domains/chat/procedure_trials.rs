// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tries a team procedure before anybody relies on it: one question is answered without the change and with
//! it, from the same plan, and both answers are held against the steps. Nothing is saved as a procedure, and
//! the two answers are kept for an hour under the name of the person who asked.

use super::planned_evidence::post_to_operator;
use super::procedures::{edited, known, names_in, refusal, who_changes};
use super::regular_checks::{ask_when_free, count_reading};
use super::*;
use crate::repos::chat::procedures::Procedure;
use crate::repos::chat::{delete_persisted_chat_session, read_sealed, share_sealed};
use crate::repos::operations::investigations::new_id;

const KIND: &str = "procedure-trial";
const KEPT_SECS: u64 = 3600;
const MAX_QUESTION: usize = 1000;
/// Two full answers and the scores.
const RUN_DEADLINE: Duration = Duration::from_secs(1200);
const SCORE_DEADLINE: Duration = Duration::from_secs(180);
/// A trial asks the model three times, so one runs at a time.
static PLACE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

struct Trial {
    id: String,
    owner: Value,
    lang: &'static str,
    question: String,
    /// The saved procedure when it was changed, and nothing when the trial is about having one at all.
    before: Option<Procedure>,
    after: Procedure,
}

impl Trial {
    async fn write(&self, state: &AppState, mut content: Value) {
        content["owner"] = self.owner.clone();
        content["against"] = if self.before.is_some() { "saved" } else { "none" }.into();
        content["fits"] = self.after.fits_question(&self.question, &names_in(&self.question)).into();
        share_sealed(&state.db, KIND, &self.id, &content, KEPT_SECS).await;
    }
}

fn owner_of(viewer: &PrivateDataViewer) -> Value {
    viewer.restriction().map_or(Value::Null, |(owner, _)| owner.into())
}

/// What the trial compares. A saved procedure without a change is compared with having none.
fn compared(saved: Option<Procedure>, body: &Value) -> Result<(Option<Procedure>, Procedure), &'static str> {
    let mut body = body.clone();
    // When incidents begin it is not part of a trial, and a draft may still have no name.
    body["incidents"] = false.into();
    if saved.is_none() && body["name"].as_str().is_none_or(|name| name.trim().is_empty()) {
        body["name"] = "-".into();
    }
    let mut after = edited(saved.clone().unwrap_or_default(), &body)?;
    after.on = true;
    let is_changed = |old: &Procedure| old.steps != after.steps;
    Ok((saved.filter(is_changed), after))
}

async fn run(state: &AppState, store: &SharedChatStore, asker: impl Fn(Option<Value>, Vec<Procedure>) -> Asker, trial: &Trial) -> Result<Value, &'static str> {
    let ask = json!({ "message": trial.question, "session_id": format!("trial-{}", trial.id), "locale": trial.lang, "include_visuals": false });
    let before: Vec<Procedure> = trial.before.clone().into_iter().collect();
    let (first, _, basis) = ask_when_free(state, store, || asker(None, before.clone()), &ask).await?;
    trial.write(state, json!({ "status": "running", "at": "after" })).await;
    let plan = Some(basis.plan).filter(|plan| !plan.is_null());
    let (second, _, _) = ask_when_free(state, store, || asker(plan.clone(), vec![trial.after.clone()]), &ask).await?;
    trial.write(state, json!({ "status": "running", "at": "score" })).await;
    let auth = asker(None, Vec::new()).auth;
    let ask = json!({ "question": trial.question, "steps": trial.after.steps, "first": first, "second": second });
    let scored = post_to_operator(&state.upstream, &auth, "/chat/procedure-score", &ask, SCORE_DEADLINE).await.unwrap_or(Value::Null);
    count_reading(&state.db, &format!("trial-{}", trial.id), "chat.procedure_score", &scored).await;
    let scored = if scored["available"] == true { json!({ "before": scored["first"], "after": scored["second"], "steps": scored["steps"], "points": scored["points"] }) } else { Value::Null };
    Ok(json!({ "status": "done", "before": first, "after": second, "score": scored }))
}

/// Begins a trial of the sent fields, saved or not.
pub(super) async fn api_procedure_trial(State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(refused) = who_changes(&state, &headers).await {
        return refused;
    }
    let Ok(body) = serde_json::from_slice::<Value>(&body) else { return refusal(StatusCode::BAD_REQUEST, "invalid_json") };
    if !body.is_object() {
        return refusal(StatusCode::BAD_REQUEST, "invalid_json");
    }
    let question = redact_sensitive_text(body["question"].as_str().unwrap_or("").trim());
    if question.chars().count() < 4 || question.chars().count() > MAX_QUESTION {
        return refusal(StatusCode::UNPROCESSABLE_ENTITY, "invalid_question");
    }
    let saved = match body["id"].as_str().filter(|id| !id.is_empty()) {
        Some(id) => match known(&state, id).await {
            Ok(one) => Some(one),
            Err(refused) => return refused,
        },
        None => None,
    };
    let (before, after) = match compared(saved, &body) {
        Ok(both) => both,
        Err(code) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let Ok(place) = PLACE.try_acquire() else { return refusal(StatusCode::TOO_MANY_REQUESTS, "trial_running") };
    let (viewer, principal) = tokio::join!(private_data_viewer(&state, &headers), crate::access_gate::signed_in_principal(&state, &headers));
    let lang = if body["lang"] == "en" { "en" } else { "ko" };
    let trial = Trial { id: new_id(), owner: owner_of(&viewer), lang, question, before, after };
    trial.write(&state, json!({ "status": "running", "at": "before" })).await;
    let id = trial.id.clone();
    tokio::spawn(async move {
        let _place = place;
        let asker = |plan_again, trial_procedures| Asker {
            viewer: viewer.clone(), auth: SafeAuthHeaders { repeated: true, ..extract_safe_auth_headers(&headers) }, principal: principal.clone(), from_scratch: true, plan_again, trial_procedures: Some(trial_procedures),
        };
        let ended = tokio::time::timeout(RUN_DEADLINE, run(&state, &store, asker, &trial)).await.unwrap_or(Err("time_limit"));
        // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
        delete_persisted_chat_session(&state.db, &format!("trial-{}", trial.id)).await;
        trial.write(&state, ended.unwrap_or_else(|reason| json!({ "status": "failed", "reason": reason }))).await;
    });
    secure_json_response(StatusCode::ACCEPTED, json!({ "trial": id }))
}

pub(super) async fn api_procedure_trial_state(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let found = read_sealed::<Value>(&state.db, KIND, &id).await;
    let owner = owner_of(&private_data_viewer(&state, &headers).await);
    match found.filter(|found| found["owner"] == owner) {
        Some(mut found) => {
            found.as_object_mut().map(|found| found.remove("owner"));
            secure_json_response(StatusCode::OK, found)
        }
        None => refusal(StatusCode::NOT_FOUND, "trial_not_found"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_compares_with_the_saved_steps_only_when_they_changed() {
        let saved = Procedure { id: "a".into(), name: "n".into(), steps: "1. a".into(), on: false, words: vec!["slow".into()], ..Procedure::default() };
        let (before, after) = compared(Some(saved.clone()), &json!({ "steps": "1. b", "incidents": true })).expect("valid");
        assert_eq!((before.map(|one| one.steps), after.steps.as_str(), after.on, after.incidents), (Some("1. a".into()), "1. b", true, false));
        let (before, _) = compared(Some(saved), &json!({ "steps": "1. a", "words": ["late"] })).expect("valid");
        assert!(before.is_none(), "other words do not change the answer");
        assert!(compared(None, &json!({ "name": "", "steps": "1. a" })).is_ok_and(|(before, _)| before.is_none()));
        assert_eq!(compared(None, &json!({ "steps": "" })).err(), Some("invalid_steps"));
    }
}
