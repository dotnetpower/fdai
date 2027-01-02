// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The error lines that applications wrote. Core reads them from Log Analytics with one fixed query,
//! because Core knows the workspaces that may be read and holds the access to them.

use super::*;
use crate::domains::service_bridge::{forward_json_within, resolve_backend_service_url};
use crate::repos::chat::{log_line_period, LookupResult};
use fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup;

/// Core gives a single read of Azure 22 seconds.
const CORE_DEADLINE: Duration = Duration::from_secs(30);
const INSIDE_A_MACHINE: Duration = Duration::from_secs(60);
/// Watching the processor takes this much longer.
const WATCHED: Duration = Duration::from_secs(70);
const NOT_READ: &str = "The error lines of applications could not be read now. This is not zero: say so, and that the operator can open the log tables in Log Analytics.";

pub(super) async fn application_log_lines(
    state: &AppState,
    auth: &SafeAuthHeaders,
    lookup: &EvidenceLookup,
) -> LookupResult {
    let names: Vec<String> = lookup.names.iter().map(|name| name.rsplit('/').next().unwrap_or(name).to_string()).collect();
    let period = log_line_period(&state.db, lookup).await;
    let (from, to) = period.clone().unwrap_or_default();
    let mut record = LookupResult {
        source: String::from("log"),
        what: format!(
            "error lines that {} wrote, {} to {}",
            if names.is_empty() { String::from("applications and containers") } else { names.join(", ") },
            format_iso_utc_to_kst(&from),
            format_iso_utc_to_kst(&to)
        ),
        lines: vec![String::from(NOT_READ)],
        ..LookupResult::default()
    };
    if period.is_none() {
        return record;
    }
    let body = json!({ "names": names, "from": from, "to": to });
    if let Some(answer) = ask_core(state, auth, "/internal/log/lines", &body).await {
        describe(&mut record, &answer);
    }
    if lookup.has_place() || !lookup.types.is_empty() {
        record.lines.push(String::from("Log lines cannot be restricted by subscription, resource group or type. Say that these lines are not restricted by it."));
    }
    record
}

/// Asks Core for something that only its identity can read. `None` when it gave no answer.
pub(super) async fn ask_core(state: &AppState, auth: &SafeAuthHeaders, path: &str, body: &Value) -> Option<Value> {
    let mut headers = HeaderMap::new();
    let authorization = match &auth.authorization {
        Some(own) => Some(own.clone()),
        None => state.upstream.resolve_effective_auth(None).await,
    };
    if let Some(value) = authorization.and_then(|value| HeaderValue::from_str(&value).ok()) {
        headers.insert(axum::http::header::AUTHORIZATION, value);
    }
    let lent = auth.azure_once.as_ref().filter(|_| path == "/internal/azure/read").and_then(|lent| HeaderValue::from_str(&lent.0).ok());
    // A refused read is made a second time with the lent sign-in.
    let deadline = if lent.is_some() { CORE_DEADLINE * 2 } else { CORE_DEADLINE };
    // Commands inside a machine take longer than any other read.
    let deadline = if body["inside"].as_array().is_some_and(|machines| !machines.is_empty()) { deadline + INSIDE_A_MACHINE } else { deadline };
    let watches = body["reads"].as_array().into_iter().flatten().any(|read| read["kind"] == "inside" && read["look"] == "cpu");
    let deadline = if watches { deadline + WATCHED } else { deadline };
    if let Some(mut value) = lent {
        value.set_sensitive(true);
        headers.insert(AZURE_ONCE_HEADER, value);
    }
    let url = format!("{}{path}", resolve_backend_service_url("FDAI_CORE_URL", "http://127.0.0.1:8014"));
    let (status, Json(answer)) = forward_json_within(deadline, axum::http::Method::POST, &url, &headers, Some(body)).await;
    if !status.is_success() {
        eprintln!("chat evidence: Core did not answer {path}: HTTP {}", status.as_u16());
    }
    status.is_success().then_some(answer)
}

fn describe(record: &mut LookupResult, answer: &Value) {
    let number = |value: &Value| value.as_u64().unwrap_or(0);
    let (read, unread) = (number(&answer["workspaces_read"]), number(&answer["workspaces_unread"]));
    if read == 0 {
        if unread == 0 {
            record.lines = vec![String::from("No Log Analytics workspace is in the observed scope, so no application log can be read. This is not zero.")];
        }
        return;
    }
    let groups = answer["groups"].as_array().map(Vec::as_slice).unwrap_or_default();
    let total = number(&answer["total"]);
    // Nothing in a part of the places says nothing about the others.
    record.total = if total == 0 && unread > 0 { None } else { i64::try_from(total).ok() };
    record.lines.clear();
    if unread > 0 {
        record.lines.push(format!("{unread} of {} log workspaces could not be read, so there can be more lines than these.", read + unread));
    }
    if total == 0 && unread > 0 {
        record.lines.push(String::from("No line with an error was found in the others. This is not zero: say how many were not read, and never that there are no errors."));
    } else if total == 0 {
        record.lines.push(String::from("No line with an error was found in the log tables that were read. An application that sends no log to a workspace is not covered."));
    } else {
        record.lines.push(String::from("Equal lines are counted together. The words are those of the application, not a confirmed cause."));
    }
    for group in groups {
        let text = |key: &str| group[key].as_str().unwrap_or("").to_string();
        let source = text("source");
        record.listed = record.listed.saturating_add(usize::try_from(number(&group["count"])).unwrap_or(0));
        record.lines.push(format!(
            "- {source} | {} lines | first {} | last {} | table {} | {}",
            number(&group["count"]),
            format_iso_utc_to_kst(&text("first")),
            format_iso_utc_to_kst(&text("last")),
            text("table"),
            text("example"),
        ));
        if source.len() >= 2 && !record.identifiers.contains(&source) {
            record.identifiers.push(source);
        }
        record.observed_at = record.observed_at.clone().max(text("last"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_were_not_read_are_never_zero() {
        let mut record = LookupResult { lines: vec![String::from(NOT_READ)], ..LookupResult::default() };
        describe(&mut record, &json!({"workspaces_read": 0, "workspaces_unread": 3, "total": 0, "groups": []}));
        assert_eq!((record.total, record.lines[0].as_str()), (None, NOT_READ));
        describe(&mut record, &json!({"workspaces_read": 3, "workspaces_unread": 8, "total": 0, "groups": []}));
        assert_eq!(record.total, None, "nothing in 3 of 11 places is no zero");
        describe(&mut record, &json!({"workspaces_read": 3, "workspaces_unread": 0, "total": 0, "groups": []}));
        assert_eq!(record.total, Some(0));

        describe(&mut record, &json!({"workspaces_read": 2, "workspaces_unread": 1, "total": 9, "groups": [
            {"table": "ContainerLogV2", "source": "pod-a", "count": 7, "first": "2026-12-28T01:00:00Z", "last": "2026-12-28T02:00:00Z", "example": "error: refused"}
        ]}));
        assert_eq!((record.total, record.listed), (Some(9), 7));
        assert!(record.lines[0].starts_with("1 of 3 log workspaces could not be read"));
        assert!(record.lines[2].contains("pod-a | 7 lines") && record.lines[2].ends_with("error: refused"));
    }
}
