// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Another system starts a check: an alert tool or a pipeline calls one address, and FDAI asks the question
//! that a person wrote for it. The caller is known by a signature over the request and needs no sign-in. It
//! gets no answer, only where the answer will stand. What it sends is material for the answer, like an
//! attached file, and never an instruction. The run reads with the least role, as every regular check does.

use super::regular_checks::{may_ask, run_called, Asked};
use super::*;
use crate::repos::chat::first_time;
use crate::repos::chat::regular_checks::{self as records, Check, Progress, CALLED};
use fdai_contracts::digest::{now_unix_secs, sha256_hex_raw};
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
use fdai_http_runtime::ring::hmac;
use std::collections::HashMap;

/// The same path is open in `FDAI_CONSOLE_OPEN_PATHS` of the deployment scripts.
pub(crate) const PATH: &str = "/api/v1/outside-calls";
const MAX_BODY_BYTES: usize = 64 * 1024;
/// How old a request with a time may be.
const TOLERANCE_SECONDS: i64 = 300;
/// A request without a time counts once for this long.
const ONCE_FOR_SECONDS: u64 = 7 * 86_400;
/// How many calls start a run within a day, so that a storm of alerts does not use up the AI budget.
const PER_DAY: usize = 24;
/// Requests that are looked at together. The rest is turned away before the database is asked.
static LOOKED_AT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

/// The key of one check. It comes from the secret of this installation, so nothing of it is stored.
pub(super) fn key_of(check: &Check) -> Option<String> {
    let secret = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN").ok().filter(|secret| secret.trim().len() >= 16)?;
    Some(key_from(secret.trim(), &check.id, check.key_no))
}

fn key_from(secret: &str, id: &str, number: u32) -> String {
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()), format!("fdai-outside-call-v1:{id}:{number}").as_bytes());
    format!("whsec_{}", STANDARD.encode(tag.as_ref()))
}

pub(super) fn address_of(check: &Check) -> String {
    format!("{PATH}?check={}", check.id)
}

/// Who signed, and what makes this request different from every other one.
#[derive(Debug, PartialEq, Eq)]
struct Signed {
    unique: String,
    once_for: u64,
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok().map(str::trim).filter(|value| !value.is_empty())
}

fn is_signed(key: &[u8], parts: &[&[u8]], tag: &[u8]) -> bool {
    hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, key), &parts.concat(), tag).is_ok()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    (text.len() == 64 && text.is_ascii()).then(|| (0..64).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect::<Option<Vec<u8>>>())?
}

/// Three ways to sign: the Standard Webhooks headers, the one of GitHub and the one of Grafana.
fn signed(headers: &HeaderMap, body: &[u8], key: &str, now: i64) -> Option<Signed> {
    if let (Some(id), Some(at), Some(tags)) = (header_text(headers, "webhook-id"), header_text(headers, "webhook-timestamp"), header_text(headers, "webhook-signature")) {
        let raw = STANDARD.decode(key.strip_prefix("whsec_")?).ok()?;
        let is_fresh = at.parse::<i64>().is_ok_and(|at| now.abs_diff(at) <= TOLERANCE_SECONDS.unsigned_abs());
        let content: [&[u8]; 5] = [id.as_bytes(), b".", at.as_bytes(), b".", body];
        let fits = tags.split(' ').take(5).filter_map(|tag| STANDARD.decode(tag.strip_prefix("v1,")?).ok()).any(|tag| is_signed(&raw, &content, &tag));
        // Twice the tolerance, because a clock can be wrong in both directions.
        return (is_fresh && fits).then(|| Signed { unique: format!("id:{id}"), once_for: TOLERANCE_SECONDS.unsigned_abs() * 2 + 60 });
    }
    let tag = header_text(headers, "x-hub-signature-256").and_then(|tag| tag.strip_prefix("sha256=")).or_else(|| header_text(headers, "x-grafana-alerting-signature"))?;
    is_signed(key.as_bytes(), &[body], &from_hex(tag)?).then(|| Signed { unique: format!("body:{}", sha256_hex_raw(body)), once_for: ONCE_FOR_SECONDS })
}

/// What the caller sent, as the text of a file. JSON gets one line for each value.
fn material(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let text = serde_json::from_str::<Value>(&text).ok().and_then(|sent| serde_json::to_string_pretty(&sent).ok()).unwrap_or_else(|| text.into_owned());
    let text: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    redact_sensitive_text(text.trim())
}

/// How many runs other systems started within the last day.
fn calls_of_today(progress: &Progress, now: i64) -> usize {
    progress.runs.iter().filter(|run| !run.by_hand && run.at > now - 86_400).count()
}

fn answer(status: StatusCode, body: Value) -> Response {
    secure_json_response(status, body)
}

/// The same words for an unknown check, a wrong key and an old request, so that nobody learns which one it is.
fn not_accepted() -> Response {
    answer(StatusCode::UNAUTHORIZED, json!({ "error": "signature_not_accepted" }))
}

pub(super) async fn api_outside_call(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(_place) = LOOKED_AT.try_acquire() else { return answer(StatusCode::TOO_MANY_REQUESTS, json!({ "error": "busy" })) };
    if body.len() > MAX_BODY_BYTES {
        return answer(StatusCode::PAYLOAD_TOO_LARGE, json!({ "error": "too_large", "most_bytes": MAX_BODY_BYTES }));
    }
    let now = i64::try_from(now_unix_secs()).unwrap_or(0);
    let id = query.get("check").map(String::as_str).unwrap_or_default();
    let (check, progress) = match records::read(&state.db, id).await {
        Ok(Some(found)) if found.0.cadence == CALLED => found,
        Ok(_) => return not_accepted(),
        Err(_) => return answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "not_readable" })),
    };
    let Some(signed) = key_of(&check).and_then(|key| signed(&headers, &body, &key, now)) else { return not_accepted() };
    let result = format!("/chat/sessions/{}", check.session_id());
    let told = |status: StatusCode, word: &str| answer(status, json!({ "status": word, "result": result }));
    if header_text(&headers, "x-github-event") == Some("ping") {
        return told(StatusCode::OK, "ready");
    }
    if !state.db.mutations_allowed() {
        return answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "db_writes_disabled" }));
    }
    if !check.enabled || !progress.paused.is_empty() {
        return told(StatusCode::CONFLICT, "switched_off");
    }
    let over = check.until > 0 && now >= check.until;
    if let Some(reason) = over.then_some("finished").or_else(|| progress.must_stop(may_ask(&state, &check), now)) {
        let stopped = records::stop(&state.db, &check, progress, reason, now).await;
        return if stopped.is_ok() { told(StatusCode::CONFLICT, "switched_off") } else { answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "not_saved" })) };
    }
    if progress.is_running(now) {
        return told(StatusCode::ACCEPTED, "already_running");
    }
    if calls_of_today(&progress, now) >= PER_DAY {
        return told(StatusCode::TOO_MANY_REQUESTS, "daily_limit");
    }
    match first_time(&state.db, "outside-call", &format!("{}:{}", check.id, signed.unique), signed.once_for).await {
        Ok(true) => {}
        Ok(false) => return told(StatusCode::OK, "already_taken"),
        Err(_) => return answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "not_saved" })),
    }
    match records::claim(&state.db, &check, &progress, false, now).await {
        Ok(true) => {}
        Ok(false) => return told(StatusCode::ACCEPTED, "already_running"),
        Err(_) => return answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "not_saved" })),
    }
    let sent = Some(material(&body)).filter(|text| !["", "{}", "null"].contains(&text.as_str()));
    tokio::spawn(async move { run_called(&state, &store, Asked { check, before: progress, sent }).await });
    told(StatusCode::ACCEPTED, "started")
}

#[cfg(test)]
#[path = "outside_calls_tests.rs"]
mod tests;
