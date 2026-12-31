// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Activity Log of one subscription for the detection rules of the shield.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};

use super::is_safe_graph_next_link;
use super::read_windows::{ReadPositions, MAX_CATCH_UP_MS, MINUTE_MS};
use crate::mandatory_monitoring_observer::activity_log_direct::encode;
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;

const SOURCE: &str = "activity_log";
/// The rules look at half an hour, and records reach Azure Resource Manager up to 20 minutes late.
const WINDOW_MS: i64 = 50 * MINUTE_MS;
const MAX_PAGES: usize = 50;

pub(super) struct ActivityLog {
    /// `{"value": [...]}`; `None` when nothing could be read.
    pub events: Option<Value>,
    pub blind_spot: Option<String>,
}

/// Reads every page since the last complete read, at least the last 50 minutes.
pub(super) async fn read_activity_log(
    arm_base: &str,
    token: &str,
    subscription_id: &str,
    now_ms: i64,
    positions: &mut ReadPositions,
) -> ActivityLog {
    let last = positions.with(|p| p.read_through(SOURCE, subscription_id)).unwrap_or(now_ms).min(now_ms);
    let earliest = now_ms - MAX_CATCH_UP_MS;
    let since = last - WINDOW_MS;
    let mut blind_spot = (since < earliest).then(|| String::from("activity_log:PauseTooLong"));
    // Azure refuses the request without a time filter.
    let filter = format!("eventTimestamp ge '{}'", format_iso_utc(since.max(earliest)));
    let mut next = Some(format!(
        "{arm_base}/subscriptions/{subscription_id}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter={}",
        encode(&filter)
    ));
    let mut events: Vec<Value> = Vec::new();
    let mut pages = 0;
    while let Some(url) = next.take() {
        if pages == MAX_PAGES {
            blind_spot = Some(String::from("activity_log:Truncated"));
            break;
        }
        pages += 1;
        let page = match super::send_arm_json(Method::GET, &url, token, None).await {
            Ok(page) => page,
            Err(e) => {
                let reason = if e.contains("403") || e.contains("401") { "PermissionDenied" } else { "QueryFailed" };
                blind_spot = Some(format!("activity_log:{reason}"));
                break;
            }
        };
        events.extend(page.get("value").and_then(Value::as_array).cloned().unwrap_or_default());
        if let Some(link) = page.get("nextLink").and_then(Value::as_str).filter(|l| !l.trim().is_empty()) {
            if is_safe_graph_next_link(arm_base, link) {
                next = Some(link.trim().to_string());
            } else {
                blind_spot = Some(String::from("activity_log:Truncated"));
            }
        }
    }
    let unread = blind_spot.as_deref().is_some_and(|b| b.ends_with("Failed") || b.ends_with("Denied"));
    if !unread {
        positions.with(|p| p.advance(SOURCE, subscription_id, now_ms));
    }
    let has_any = !unread || !events.is_empty();
    super::own_acts::leave_out(&mut events, now_ms).await;
    super::own_acts::leave_out_protection(&mut events, arm_base, token).await;
    let events = has_any.then(|| json!({ "value": without_steps(events) }));
    ActivityLog { events, blind_spot }
}

/// Azure writes one record when an operation starts, one when it is accepted, and one when it ends. Where the
/// end is known, the steps before it would count the same act up to three times.
fn without_steps(events: Vec<Value>) -> Vec<Value> {
    let text = |e: &Value, ptr: &str| e.pointer(ptr).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let key = |e: &Value| (text(e, "/correlationId"), text(e, "/operationName/value"), text(e, "/resourceId"));
    let is_step = |e: &Value| matches!(text(e, "/status/value").as_str(), "started" | "accepted" | "start" | "accept");
    let ended: BTreeSet<_> = events.iter().filter(|e| !is_step(e)).map(key).collect();
    let mut seen = BTreeSet::new();
    events
        .into_iter()
        .filter(|e| {
            let key = key(e);
            // Without a correlation id nothing says that two records belong together.
            key.0.is_empty() || (!(is_step(e) && ended.contains(&key)) && seen.insert((key, text(e, "/status/value"))))
        })
        .collect()
}

/// A failed request counts as an attempt that was refused unless Azure names another reason. A wrong value,
/// a name that is taken or a fault of Azure says nothing about the rights of the account.
pub(super) fn may_be_refused(operation: &str, event: &Value) -> bool {
    const REFUSED: &[&str] = &["authorizationfailed", "forbidden", "unauthorized", "disallowed", "denyassignment", "scopelocked", "accessdenied"];
    const OTHER: &[&str] = &[
        "badrequest",
        "notfound",
        "conflict",
        "preconditionfailed",
        "internalservererror",
        "serviceunavailable",
        "gatewaytimeout",
        "requesttimeout",
        "resourceoperationfailure",
    ];
    // Azure Policy writes such a record about every resource that a policy looks at. Only `deny` refuses.
    if operation.starts_with("microsoft.authorization/policies/") && !operation.contains("/deny") {
        return false;
    }
    let text = |pointer: &str| event.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
    let reason = [text("/subStatus/value"), text("/properties/statusCode"), text("/properties/statusMessage")].join(" ");
    REFUSED.iter().any(|word| reason.contains(word)) || !OTHER.iter().any(|word| reason.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mandatory_monitoring_observer::source_windows::SourcePositions;
    use std::sync::{Arc, Mutex};

    const NOW: i64 = 1_780_272_000_000;

    #[test]
    fn one_operation_counts_once() {
        let event = |status: &str, id: &str| json!({"correlationId": id, "operationName": {"value": "Microsoft.Compute/virtualMachines/write"},
            "resourceId": "/subscriptions/s/x", "status": {"value": status}});
        let left = without_steps(vec![event("Succeeded", "a"), event("Accepted", "a"), event("Started", "a"), event("Started", "b"), event("Failed", "c"), event("Failed", "c")]);
        let status: Vec<&str> = left.iter().filter_map(|e| e["status"]["value"].as_str()).collect();
        assert_eq!(status, ["Succeeded", "Started", "Failed"]);
    }

    #[test]
    fn only_a_refused_request_counts_as_a_probe() {
        let write = "microsoft.app/jobs/write";
        let with = |code: &str, message: &str| json!({ "subStatus": { "value": code }, "properties": { "statusCode": code, "statusMessage": message } });
        for (code, message) in [("BadRequest", "{}"), ("NotFound", "{}"), ("Conflict", "MissingSubscriptionRegistration"), ("", "ResourceOperationFailure")] {
            assert!(!may_be_refused(write, &with(code, message)), "{code} {message}");
        }
        for (code, message) in [
            ("Forbidden", "AuthorizationFailed"),
            ("Conflict", "ScopeLocked"),
            ("BadRequest", "InvalidTemplateDeployment: RequestDisallowedByPolicy"),
            ("", ""),
            ("SomethingNew", ""),
        ] {
            assert!(may_be_refused(write, &with(code, message)), "{code} {message}");
        }
        assert!(!may_be_refused("microsoft.authorization/policies/auditifnotexists/action", &with("", "")));
        assert!(may_be_refused("microsoft.authorization/policies/deny/action", &with("", "")));
    }

    #[tokio::test]
    async fn the_log_is_asked_with_a_time_and_read_to_the_last_page() -> Result<(), String> {
        use fdai_http_runtime::axum::{extract::RawQuery, http::StatusCode, response::IntoResponse, Json, Router};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let base = format!("http://{}", listener.local_addr().map_err(|e| e.to_string())?);
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let (log, link) = (asked.clone(), format!("{base}/page2?x=1"));
        let app = Router::new().fallback(move |RawQuery(q): RawQuery| {
            let (log, link) = (log.clone(), link.clone());
            async move {
                let q = q.unwrap_or_default();
                log.lock().expect("log").push(q.clone());
                if q == "x=1" {
                    return Json(json!({"value": [{"eventDataId": "2"}]})).into_response();
                }
                if !q.contains("filter=eventTimestamp") {
                    return (StatusCode::BAD_REQUEST, "The filter criteria is not specified.").into_response();
                }
                Json(json!({"value": [{"eventDataId": "1"}], "nextLink": link})).into_response()
            }
        });
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let mut positions = SourcePositions::default();
        positions.advance(SOURCE, "s", NOW - 180 * MINUTE_MS);
        let mut positions = ReadPositions::of_test(positions);
        let read = read_activity_log(&base, "t", "s", NOW, &mut positions).await;
        assert_eq!(read.events.and_then(|e| e["value"].as_array().map(Vec::len)), Some(2));
        assert_eq!(read.blind_spot, None);
        let from = encode(&format_iso_utc(NOW - 230 * MINUTE_MS));
        assert!(asked.lock().expect("log")[0].contains(&from), "starts where the last read ended");
        assert_eq!(positions.with(|p| p.read_through(SOURCE, "s")), Some(NOW));
        server.abort();

        let failed = read_activity_log(&base, "t", "s", NOW + 60 * MINUTE_MS, &mut positions).await;
        assert!(failed.events.is_none() && failed.blind_spot.as_deref() == Some("activity_log:QueryFailed"));
        assert_eq!(positions.with(|p| p.read_through(SOURCE, "s")), Some(NOW), "a failed read keeps the position");
        Ok(())
    }
}
