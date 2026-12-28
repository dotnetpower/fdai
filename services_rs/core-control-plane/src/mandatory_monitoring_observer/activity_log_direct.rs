//! Direct Activity Log reads over ARM (`Microsoft.Insights/eventtypes/management/values`).
//!
//! `AzureActivity` in Log Analytics exists only when an operator routed the subscription's Activity
//! Log there. ARM keeps the same events for 90 days for every subscription the identity can read, so
//! the fast lane reads them directly and merges the result with whatever Log Analytics returns.
//!
//! Rows are projected to the exact column names of [`super::collectors::LA_AZURE_ACTIVITY_10M_KQL`]
//! so both sources share one mapper. Only whitelisted request-body scalars survive; the body itself
//! is never kept, logged, or returned.
//!
//! Azure writes the request body only on the `Started` record of an operation, never on the final
//! one. Rules judge final records, so [`ActivityRowBuilder`] carries the values over from the start.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

use fdai_http_runtime::serde_json::{self, Map, Value};
use futures_util::stream::{self, StreamExt as _};

use super::collectors::{format_iso_utc, COVERAGE_ARM_CONCURRENCY};
use super::telemetry_source::MandatoryTelemetrySource;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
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
    let mut builder = ActivityRowBuilder::new(target.subscription_id.trim());
    let state = read_pages(src, target, since_ms, per_call, deadline, &mut builder).await;
    (builder.finish(), state)
}

async fn read_pages(
    src: &dyn MandatoryTelemetrySource,
    target: &DirectReadTarget,
    since_ms: i64,
    per_call: Duration,
    deadline: Instant,
    builder: &mut ActivityRowBuilder,
) -> DirectReadState {
    let sub = target.subscription_id.trim();
    if !is_valid_subscription_id(sub) {
        return DirectReadState::Failed(String::from("invalid_subscription_id"));
    }
    let mut truncated = false;
    for batch in build_activity_log_rg_batches(target.resource_groups.as_deref()) {
        let mut next = match first_page_path(sub, since_ms, batch.as_deref()) {
            Ok(p) => Some(p),
            Err(e) => return DirectReadState::Failed(e),
        };
        let mut pages = 0_usize;
        while let Some(path) = next.take() {
            if pages >= MAX_ACTIVITY_LOG_PAGES {
                truncated = true;
                break;
            }
            pages += 1;
            if Instant::now() >= deadline {
                return DirectReadState::Failed(String::from("lane_deadline_exceeded"));
            }
            let page = match tokio::time::timeout(per_call, src.arm_get(&path)).await {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return DirectReadState::Failed(status_only(&e)),
                Err(_) => return DirectReadState::Failed(String::from("source_call_timeout")),
            };
            let Some(events) = page.get("value").and_then(Value::as_array) else {
                return DirectReadState::Failed(String::from("malformed_response"));
            };
            events.iter().for_each(|e| builder.push(e));
            next = extract_safe_arm_next_link(&page, ARM_BASE_URL)
                .and_then(|u| u.strip_prefix(ARM_BASE_URL).map(String::from));
            // A present but rejected link means unread pages, not the end of the data.
            if next.is_none() && page.get("nextLink").and_then(Value::as_str).is_some_and(|l| !l.trim().is_empty()) {
                truncated = true;
            }
        }
    }
    if truncated {
        DirectReadState::Truncated
    } else if target.resource_groups.as_ref().is_some_and(|g| !g.is_empty()) {
        DirectReadState::Scoped
    } else {
        DirectReadState::Complete
    }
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

type RequestColumns = Vec<(&'static str, String)>;

/// Whitelisted values of the request body; empty when the record carries no body.
fn request_columns(event: &Value) -> RequestColumns {
    let body = request_body(event);
    if body.as_object().is_none_or(Map::is_empty) {
        return Vec::new();
    }
    super::collectors::ACTIVITY_REQUEST_COLUMNS
        .iter()
        .map(|(column, pointer)| (*column, text(&body, pointer)))
        .filter(|(_, value)| !value.is_empty())
        .chain(std::iter::once(("HasRequestBody", String::from("true"))))
        .collect()
}

fn is_opening_status(status: &str) -> bool {
    ["start", "started", "accept", "accepted"].iter().any(|s| status.eq_ignore_ascii_case(s))
}

/// Records of one operation on one resource: `(correlation id, operation, resource)`, lowercase.
type OperationKey = (String, String, String);

fn operation_key(event: &Value) -> OperationKey {
    let id = match text(event, "/correlationId") {
        id if id.is_empty() => text(event, "/operationId"),
        id => id,
    };
    let resource = text(event, "/resourceId");
    (
        id.to_ascii_lowercase(),
        text(event, "/operationName/value").to_ascii_lowercase(),
        resource.trim_end_matches('/').to_ascii_lowercase(),
    )
}

fn event_time_ms(event: &Value) -> i64 {
    parse_iso8601_utc_ms(&text(event, "/eventTimestamp")).unwrap_or(0)
}

struct OpenedRequest {
    operation_id: String,
    at_ms: i64,
    columns: RequestColumns,
}

/// Builds rows from the lifecycle records of one subscription, in any order and across pages.
struct ActivityRowBuilder {
    subscription_id: String,
    opened: BTreeMap<OperationKey, Vec<OpenedRequest>>,
    closed: Vec<ClosedOperation>,
}

struct ClosedOperation {
    key: OperationKey,
    operation_id: String,
    at_ms: i64,
    row: Value,
}

impl ActivityRowBuilder {
    fn new(subscription_id: &str) -> Self {
        Self { subscription_id: subscription_id.to_string(), opened: BTreeMap::new(), closed: Vec::new() }
    }

    fn push(&mut self, event: &Value) {
        let operation_id = text(event, "/operationId").to_ascii_lowercase();
        let at_ms = event_time_ms(event);
        if let Some(row) = activity_event_to_row(event, &self.subscription_id) {
            self.closed.push(ClosedOperation { key: operation_key(event), operation_id, at_ms, row });
        } else if is_opening_status(&text(event, "/status/value")) {
            let columns = request_columns(event);
            let key = operation_key(event);
            if !columns.is_empty() && !key.0.is_empty() {
                self.opened.entry(key).or_default().push(OpenedRequest { operation_id, at_ms, columns });
            }
        }
    }

    /// A long operation can end under another operation id, so the correlation id decides then: the
    /// newest request that began before the end.
    fn finish(self) -> Vec<Value> {
        let Self { opened, closed, .. } = self;
        closed
            .into_iter()
            .map(|mut end| {
                let has_body = end.row.get("HasRequestBody").is_some();
                let request = opened.get(&end.key).filter(|_| !has_body).and_then(|requests| {
                    requests
                        .iter()
                        .find(|r| !r.operation_id.is_empty() && r.operation_id == end.operation_id)
                        .or_else(|| requests.iter().filter(|r| r.at_ms <= end.at_ms).max_by_key(|r| r.at_ms))
                });
                if let (Some(request), Some(row)) = (request, end.row.as_object_mut()) {
                    for (column, value) in &request.columns {
                        row.insert((*column).to_string(), Value::String(value.clone()));
                    }
                }
                end.row
            })
            .collect()
    }
}

/// Projects one ARM event to the shared row shape. `None` for non-terminal lifecycle records.
#[must_use]
pub fn activity_event_to_row(event: &Value, subscription_id: &str) -> Option<Value> {
    let operation = text(event, "/operationName/value");
    let status = text(event, "/status/value");
    if operation.is_empty()
        || is_opening_status(&status)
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
    for (column, value) in request_columns(event) {
        put(column, value);
    }
    Some(Value::Object(row))
}

#[cfg(test)]
#[path = "activity_log_direct_tests.rs"]
mod tests;
