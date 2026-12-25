//! Direct Activity Log reads over ARM (`Microsoft.Insights/eventtypes/management/values`).
//!
//! `AzureActivity` in Log Analytics exists only when an operator routed the subscription's Activity
//! Log there. ARM keeps the same events for 90 days for every subscription the identity can read, so
//! the fast lane reads them directly and merges the result with whatever Log Analytics returns.
//!
//! Rows are projected to the exact column names of [`super::collectors::LA_AZURE_ACTIVITY_10M_KQL`]
//! so both sources share one mapper. Only whitelisted request-body scalars survive; the body itself
//! is never kept, logged, or returned.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

use fdai_http_runtime::serde_json::{self, Map, Value};
use futures_util::stream::{self, StreamExt as _};

use super::collectors::{format_iso_utc, COVERAGE_ARM_CONCURRENCY};
use super::telemetry_source::MandatoryTelemetrySource;
use crate::azure_log_observer::ARM_BASE_URL;
use crate::azure_log_observer_telemetry::{
    build_activity_log_rg_batches, extract_safe_arm_next_link, MAX_ACTIVITY_LOG_PAGES,
};

/// Lane source name (status, errors, truncation).
pub const SOURCE_ACTIVITY_LOG_DIRECT: &str = "arm_activity_log";
/// Activity Log records reach ARM minutes after the operation; every pull re-reads this much, and
/// the rolling event ring drops what was already evaluated.
pub const MIN_LOOKBACK_MS: i64 = 20 * 60 * 1_000;
/// Bounded by the rolling ring (65 minutes): older events could not be recognised as duplicates.
pub const MAX_LOOKBACK_MS: i64 = 60 * 60 * 1_000;

const OID_CLAIM: &str = "http://schemas.microsoft.com/identity/claims/objectidentifier";

/// One subscription to read. `resource_groups` is the operator-authorized scope, if narrowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectReadTarget {
    pub subscription_id: String,
    pub resource_groups: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectReadState {
    /// Every page of the window was read for the whole subscription.
    Complete,
    /// Read, but only for the authorized resource groups: subscription-level operations are unseen.
    Scoped,
    /// The page bound was reached; older events in the window are missing.
    Truncated,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectActivityRead {
    pub rows: Vec<Value>,
    pub subscriptions: BTreeMap<String, DirectReadState>,
}

impl DirectActivityRead {
    #[must_use]
    pub fn complete_count(&self) -> usize {
        self.subscriptions.values().filter(|s| **s == DirectReadState::Complete).count()
    }

    /// `true` only when every requested subscription was read completely.
    #[must_use]
    pub fn all_complete(&self) -> bool {
        !self.subscriptions.is_empty() && self.complete_count() == self.subscriptions.len()
    }

    #[must_use]
    pub fn is_complete(&self, subscription_id: &str) -> bool {
        self.subscriptions.get(&subscription_id.trim().to_ascii_lowercase()) == Some(&DirectReadState::Complete)
    }

    #[must_use]
    pub fn first_error(&self) -> Option<String> {
        self.subscriptions.values().find_map(|s| match s {
            DirectReadState::Failed(e) => Some(e.clone()),
            DirectReadState::Truncated => Some(String::from("page_limit_reached")),
            _ => None,
        })
    }
}

/// Window start: overlaps the previous success, and covers a full hour after a restart or outage.
#[must_use]
pub fn window_start_ms(now_ms: i64, last_success_ms: Option<i64>) -> i64 {
    let since_last = last_success_ms.map_or(MAX_LOOKBACK_MS, |t| now_ms.saturating_sub(t).saturating_add(MIN_LOOKBACK_MS));
    now_ms.saturating_sub(since_last.clamp(MIN_LOOKBACK_MS, MAX_LOOKBACK_MS))
}

fn is_valid_subscription_id(sub: &str) -> bool {
    !sub.is_empty() && sub.len() <= 64 && sub.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_valid_resource_group(rg: &str) -> bool {
    !rg.is_empty()
        && rg.len() <= 90
        && rg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'(' | b')'))
}

fn encode(raw: &str) -> String {
    use std::fmt::Write as _;
    raw.bytes().fold(String::with_capacity(raw.len() * 2), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

fn first_page_path(sub: &str, since_ms: i64, groups: Option<&[String]>) -> Result<String, String> {
    let mut filter = format!("eventTimestamp ge '{}'", format_iso_utc(since_ms));
    if let Some(groups) = groups {
        if !groups.iter().all(|g| is_valid_resource_group(g)) {
            return Err(String::from("invalid_resource_group_scope"));
        }
        let any: Vec<String> = groups.iter().map(|g| format!("resourceGroupName eq '{g}'")).collect();
        filter.push_str(&format!(" and ({})", any.join(" or ")));
    }
    Ok(format!(
        "/subscriptions/{sub}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter={}",
        encode(&filter)
    ))
}

async fn read_subscription(
    src: &dyn MandatoryTelemetrySource,
    target: &DirectReadTarget,
    since_ms: i64,
    per_call: Duration,
    deadline: Instant,
) -> (Vec<Value>, DirectReadState) {
    let sub = target.subscription_id.trim();
    if !is_valid_subscription_id(sub) {
        return (Vec::new(), DirectReadState::Failed(String::from("invalid_subscription_id")));
    }
    let mut rows = Vec::new();
    let mut truncated = false;
    for batch in build_activity_log_rg_batches(target.resource_groups.as_deref()) {
        let mut next = match first_page_path(sub, since_ms, batch.as_deref()) {
            Ok(p) => Some(p),
            Err(e) => return (rows, DirectReadState::Failed(e)),
        };
        let mut pages = 0_usize;
        while let Some(path) = next.take() {
            if pages >= MAX_ACTIVITY_LOG_PAGES {
                truncated = true;
                break;
            }
            pages += 1;
            if Instant::now() >= deadline {
                return (rows, DirectReadState::Failed(String::from("lane_deadline_exceeded")));
            }
            let page = match tokio::time::timeout(per_call, src.arm_get(&path)).await {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return (rows, DirectReadState::Failed(status_only(&e))),
                Err(_) => return (rows, DirectReadState::Failed(String::from("source_call_timeout"))),
            };
            let Some(events) = page.get("value").and_then(Value::as_array) else {
                return (rows, DirectReadState::Failed(String::from("malformed_response")));
            };
            rows.extend(events.iter().filter_map(|e| activity_event_to_row(e, sub)));
            next = extract_safe_arm_next_link(&page, ARM_BASE_URL)
                .and_then(|u| u.strip_prefix(ARM_BASE_URL).map(String::from));
            // A present but rejected link means unread pages, not the end of the data.
            if next.is_none() && page.get("nextLink").and_then(Value::as_str).is_some_and(|l| !l.trim().is_empty()) {
                truncated = true;
            }
        }
    }
    let state = if truncated {
        DirectReadState::Truncated
    } else if target.resource_groups.as_ref().is_some_and(|g| !g.is_empty()) {
        DirectReadState::Scoped
    } else {
        DirectReadState::Complete
    };
    (rows, state)
}

/// ARM error bodies can echo principals and resource names, so only `http <status>` survives.
fn status_only(err: &str) -> String {
    if let Some(rest) = err.strip_prefix("http ") {
        let code: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !code.is_empty() {
            return format!("http_{code}");
        }
    }
    let short: String = err.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_')).take(60).collect();
    short.trim().replace(' ', "_")
}

/// Reads every target with bounded concurrency; one failing subscription never hides the others.
pub async fn read_activity_log_direct(
    src: &dyn MandatoryTelemetrySource,
    targets: &[DirectReadTarget],
    since_ms: i64,
    per_call: Duration,
    deadline: Instant,
) -> DirectActivityRead {
    let results: Vec<(String, Vec<Value>, DirectReadState)> = stream::iter(targets.to_vec())
        .map(|t| async move {
            let (rows, state) = read_subscription(src, &t, since_ms, per_call, deadline).await;
            (t.subscription_id.trim().to_ascii_lowercase(), rows, state)
        })
        .buffered(COVERAGE_ARM_CONCURRENCY)
        .collect()
        .await;
    let mut out = DirectActivityRead::default();
    for (sub, rows, state) in results {
        out.rows.extend(rows);
        out.subscriptions.insert(sub, state);
    }
    out
}

fn text(v: &Value, ptr: &str) -> String {
    match v.pointer(ptr) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(list @ Value::Array(_)) => list.to_string(),
        _ => String::new(),
    }
}

/// Request body as JSON: ARM returns it as a string inside `properties.requestbody`.
fn request_body(event: &Value) -> Value {
    let raw = event
        .pointer("/properties/requestbody")
        .or_else(|| event.pointer("/properties/requestBody"));
    match raw {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
        Some(v @ Value::Object(_)) => v.clone(),
        _ => Value::Null,
    }
}

/// Projects one ARM event to the shared row shape. `None` for non-terminal lifecycle records.
#[must_use]
pub fn activity_event_to_row(event: &Value, subscription_id: &str) -> Option<Value> {
    let operation = text(event, "/operationName/value");
    let status = text(event, "/status/value");
    if operation.is_empty()
        || ["start", "started", "accept", "accepted"].contains(&status.to_ascii_lowercase().as_str())
    {
        return None;
    }
    let mut row = Map::new();
    let mut put = |k: &str, v: String| {
        if !v.is_empty() {
            row.insert(k.to_string(), Value::String(v));
        }
    };
    put("TimeGenerated", text(event, "/eventTimestamp"));
    put("EventDataId", text(event, "/eventDataId"));
    put("SubscriptionId", subscription_id.trim().to_ascii_lowercase());
    put("Caller", text(event, "/caller"));
    put("CallerIpAddress", text(event, "/httpRequest/clientIpAddress"));
    put("OperationNameValue", operation);
    put("ResourceId", text(event, "/resourceId"));
    put("ActivityStatusValue", status);
    put(
        "CallerOid",
        event
            .get("claims")
            .and_then(|c| c.get(OID_CLAIM))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    );
    let status_code = text(event, "/properties/statusCode");
    put("StatusCode", if status_code.is_empty() { text(event, "/subStatus/value") } else { status_code });
    let body = request_body(event);
    for (column, pointer) in super::collectors::ACTIVITY_REQUEST_COLUMNS {
        put(column, text(&body, pointer));
    }
    if body.as_object().is_some_and(|o| !o.is_empty()) {
        put("HasRequestBody", String::from("true"));
    }
    Some(Value::Object(row))
}

#[cfg(test)]
#[path = "activity_log_direct_tests.rs"]
mod tests;
