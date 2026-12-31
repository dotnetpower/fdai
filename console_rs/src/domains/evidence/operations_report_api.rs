// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `GET /api/v1/evidence/operations-report` and its three files. See [`crate::operations_report`].

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Path;
use axum::http::{HeaderName, HeaderValue};
use fdai_report_studio::model::{Audience, Locale};

use super::{bad_request_response, extract_auth, find_query, json, json_api_response, parse_query_pairs, AppState, HeaderMap, Response, State, StatusCode, Uri};
use super::{header, SCHEMA_VERSION};
use crate::domains::operations::CoreUnavailable;
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use crate::operations_report::{self as report, Choice, Failure, Period, Report};
use crate::repos::evidence::report_schedules::now_epoch_s;

fn choice(pairs: &[(String, String)]) -> Result<Choice, &'static str> {
    let given = |key| find_query(pairs, key).map(str::trim).filter(|v| !v.is_empty());
    let subscriptions: BTreeSet<String> =
        given("subscriptions").into_iter().flat_map(|v| v.split(',')).map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty()).collect();
    if subscriptions.iter().any(|v| v.len() > 64 || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return Err("invalid_subscriptions");
    }
    Ok(Choice {
        locale: match given("lang") {
            None | Some("ko") => Locale::Ko,
            Some("en") => Locale::En,
            _ => return Err("invalid_lang"),
        },
        audience: match given("audience") {
            None | Some("security") => Audience::Security,
            Some("operations") => Audience::Operator,
            Some("executive") => Audience::Executive,
            _ => return Err("invalid_audience"),
        },
        period: Period::parse(given("window"), given("from"), given("to"))?,
        subscriptions,
        hide_names: match given("names") {
            None | Some("shown") => false,
            Some("hidden") => true,
            _ => return Err("invalid_names"),
        },
        offset: match given("tz") {
            None | Some("kst") => (540, "KST"),
            Some("utc") => (0, "UTC"),
            _ => return Err("invalid_tz"),
        },
    })
}

/// Reports are kept per sign-in, so a kept one never reaches a person whom Core would refuse.
fn person(headers: &HeaderMap) -> String {
    super::wef_vector_pdf::sha256_hex(extract_auth(headers).unwrap_or_default().as_bytes())
}

async fn make(state: &AppState, headers: &HeaderMap, choice: &Choice) -> Result<Arc<Report>, Failure> {
    let (found, (mut names, _), roles) = tokio::join!(
        report::investigation(&state.operator_url, report::Reader::Person(extract_auth(headers))),
        report::subscription_names(&state.db),
        report::role_names(&state.db),
    );
    names.extend(roles);
    let found = found?;
    let people = report::people(state.trust_easy_auth, &found, choice).await;
    let from = report::Sources { found, names, people, made_at: now_epoch_s() };
    let made = Arc::new(report::build(&from.found, choice, from.names.clone(), from.people.clone(), from.made_at)?);
    let who = person(headers);
    report::remember(&who, &made);
    report::share(&state.db, &who, &made, &from).await;
    Ok(made)
}

fn refused(f: &Failure) -> Response {
    let status = match f {
        Failure::Period => StatusCode::BAD_REQUEST,
        Failure::Core(CoreUnavailable::Refused) => StatusCode::FORBIDDEN,
        Failure::Core(_) | Failure::Busy => StatusCode::SERVICE_UNAVAILABLE,
        Failure::Studio(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    if let Failure::Studio(e) = f {
        log(&e.to_string());
    }
    json_api_response(status, json!({ "schema_version": SCHEMA_VERSION, "ok": false, "error": f.code() }))
}

/// The reason goes to the service log only. It can hold names of the report.
fn log(text: &str) {
    eprintln!("operations report: {}", text.chars().take(400).collect::<String>());
}

pub(super) async fn api_operations_report(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> Response {
    let choice = match choice(&parse_query_pairs(uri.query())) {
        Ok(c) => c,
        Err(code) => return bad_request_response(code, "This choice is not known"),
    };
    match make(&state, &headers, &choice).await {
        Ok(r) => json_api_response(StatusCode::OK, r.preview()),
        Err(f) => refused(&f),
    }
}

pub(super) async fn api_operations_report_file(State(state): State<AppState>, headers: HeaderMap, Path(kind): Path<String>, uri: Uri) -> Response {
    let mime = match kind.as_str() {
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pdf" => "application/pdf",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return bad_request_response("invalid_file", "The file is xlsx, pdf or pptx"),
    };
    let pairs = parse_query_pairs(uri.query());
    let choice = match choice(&pairs) {
        Ok(c) => c,
        Err(code) => return bad_request_response(code, "This choice is not known"),
    };
    let who = person(&headers);
    let kept = match find_query(&pairs, "key") {
        Some(key) => match report::recall(&who, key) {
            Some(r) => Some(r),
            None => report::shared(&state.db, &who, key, &choice).await,
        },
        None => None,
    };
    let made = match kept {
        Some(r) => r,
        // The preview is no longer kept. The file then comes from the facts of now and says so by its own ID.
        None => match make(&state, &headers, &choice).await {
            Ok(r) => r,
            Err(f) => return refused(&f),
        },
    };
    let files = match made.files().await {
        Ok(f) => f,
        Err(f) => return refused(&f),
    };
    let bytes = match kind.as_str() {
        "xlsx" => &files.xlsx,
        "pdf" => &files.pdf,
        _ => &files.pptx,
    };
    let mut res = Response::new(Body::from(bytes.clone()));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, max-age=0"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", file_name(made.id(), &choice, &kind))) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(made.id()) {
        h.insert(HeaderName::from_static("x-fdai-report-id"), v);
    }
    res
}

/// The three files of one report share a name, and the shared edition can be told apart.
pub(crate) fn file_name(id: &str, c: &Choice, kind: &str) -> String {
    let edition = match c.audience {
        Audience::Executive => "executive",
        Audience::Operator => "operations",
        Audience::Security => "security",
    };
    format!("fdai-{id}-{edition}{}.{kind}", if c.hide_names { "-shared" } else { "" })
}

/// The next report is compared with the state of now. A person decides when; making a report never does it.
pub(super) async fn api_operations_report_step(State(state): State<AppState>, headers: HeaderMap, axum::Json(entry): axum::Json<report::StepEntry>) -> Response {
    let actor = match verify_mutation_auth(&headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await {
        Ok(actor) => actor,
        Err((status, code)) => return json_api_response(status, json!({ "schema_version": SCHEMA_VERSION, "ok": false, "error": code })),
    };
    match report::enter_step(&state.operator_url, extract_auth(&headers), &entry).await {
        Ok(()) => {
            state.db.note_person_action(&actor, "evidence.operations_report.step", &entry.step).await;
            json_api_response(StatusCode::OK, json!({ "schema_version": SCHEMA_VERSION, "ok": true }))
        }
        Err(f) => refused(&f),
    }
}

pub(super) async fn api_operations_report_keep(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let actor = match verify_mutation_auth(&headers, state.db.is_configured(), MutationAuthPolicy::approver_write()).await {
        Ok(actor) => actor,
        Err((status, code)) => return json_api_response(status, json!({ "schema_version": SCHEMA_VERSION, "ok": false, "error": code })),
    };
    match report::keep_as_last_report(&state.operator_url, extract_auth(&headers)).await {
        Ok(()) => {
            state.db.note_person_action(&actor, "evidence.operations_report.keep", "").await;
            json_api_response(StatusCode::OK, json!({ "schema_version": SCHEMA_VERSION, "ok": true }))
        }
        Err(f) => refused(&f),
    }
}
