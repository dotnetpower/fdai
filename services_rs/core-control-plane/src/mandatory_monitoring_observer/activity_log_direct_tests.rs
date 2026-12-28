use super::*;
use crate::mandatory_monitoring_observer::collectors::map_activity_rows_to_arm_events;
use crate::mandatory_monitoring_observer::telemetry_source::{KuduGetRequest, SourceFuture};
use fdai_http_runtime::serde_json::json;
use std::sync::Mutex;

/// 2026-06-01T00:00:00Z
const T0: i64 = 1_780_272_000_000;
const SUB: &str = "00000000-0000-0000-0000-000000000001";

/// Answers `arm_get` from a script keyed by a path fragment; records every path.
struct ArmScript {
    replies: Vec<(&'static str, Result<Value, String>)>,
    paths: Mutex<Vec<String>>,
}

impl ArmScript {
    fn new(replies: Vec<(&'static str, Result<Value, String>)>) -> Self {
        Self { replies, paths: Mutex::new(Vec::new()) }
    }
    fn paths(&self) -> Vec<String> {
        self.paths.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

fn unused<'a, T: Send + 'a>() -> SourceFuture<'a, T> {
    Box::pin(async { Err(String::from("unused")) })
}

impl MandatoryTelemetrySource for ArmScript {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        if let Ok(mut p) = self.paths.lock() {
            p.push(path.to_string());
        }
        let reply = self
            .replies
            .iter()
            .find(|(k, _)| path.contains(k))
            .map_or_else(|| Err(String::from("http 404: none")), |(_, r)| r.clone());
        Box::pin(async move { reply })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        unused()
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        unused()
    }
}

fn event(op: &str, status: &str, body: Value) -> Value {
    json!({
        "eventTimestamp": "2026-06-01T00:00:00.1234567Z",
        "eventDataId": "e-1",
        "operationName": { "value": op, "localizedValue": "x" },
        "status": { "value": status },
        "subStatus": { "value": "Created" },
        "caller": "user@example.invalid",
        "claims": { OID_CLAIM: "00000000-0000-0000-0000-0000000000aa" },
        "httpRequest": { "clientIpAddress": "203.0.113.7" },
        "resourceId": format!("/subscriptions/{SUB}/resourceGroups/rg/providers/Microsoft.X/y/z"),
        "properties": { "requestbody": body.to_string(), "secretNote": "must-not-survive" }
    })
}

fn target(groups: Option<Vec<String>>) -> Vec<DirectReadTarget> {
    vec![DirectReadTarget { subscription_id: SUB.to_string(), resource_groups: groups }]
}

async fn read(src: &ArmScript, groups: Option<Vec<String>>) -> DirectActivityRead {
    let deadline = Instant::now() + Duration::from_secs(5);
    read_activity_log_direct(src, &target(groups), T0, Duration::from_secs(1), deadline).await
}

#[test]
fn arm_event_maps_to_the_same_fields_as_a_log_analytics_row() -> Result<(), String> {
    let body = json!({
        "location": "koreacentral", "secretBody": "must-not-survive",
        "properties": { "roleDefinitionId": "role-guid", "principalId": "p-1", "sourceAddressPrefixes": ["*"] }
    });
    let row = activity_event_to_row(&event("Microsoft.Authorization/roleAssignments/write", "Succeeded", body), SUB)
        .ok_or("row expected")?;
    assert!(!row.to_string().contains("must-not-survive"));
    let mapped = map_activity_rows_to_arm_events(&[row], T0);
    let ev = mapped.first().ok_or("event expected")?;
    assert_eq!(ev.timestamp_ms, T0 + 123);
    assert_eq!(ev.subscription_id, SUB);
    assert_eq!(ev.caller, "user@example.invalid");
    assert_eq!(ev.caller_object_id, "00000000-0000-0000-0000-0000000000aa");
    assert_eq!(ev.caller_ip, "203.0.113.7");
    assert_eq!(ev.role_definition, "role-guid");
    assert_eq!(ev.target_principal_id, "p-1");
    assert_eq!(ev.location, "koreacentral");
    assert_eq!(ev.nsg_source_prefixes, vec![String::from("*")]);
    assert!(ev.is_new_resource);
    Ok(())
}

#[test]
fn non_terminal_and_unnamed_events_are_dropped_and_bad_bodies_tolerated() {
    for status in ["Started", "Accepted", "start", "ACCEPT"] {
        assert!(activity_event_to_row(&event("a/b/write", status, json!({})), SUB).is_none());
    }
    assert!(activity_event_to_row(&event("", "Succeeded", json!({})), SUB).is_none());
    let mut e = event("a/b/write", "Succeeded", json!({}));
    e["properties"]["requestbody"] = json!("{not json");
    assert!(activity_event_to_row(&e, SUB).is_some());
}

#[tokio::test]
async fn pages_are_followed_and_the_filter_is_encoded() {
    let next = format!("{ARM_BASE_URL}/subscriptions/{SUB}/providers/page2?$skipToken=abc");
    let src = ArmScript::new(vec![
        ("page2", Ok(json!({ "value": [event("a/b/delete", "Succeeded", json!({}))] }))),
        ("eventtypes", Ok(json!({ "value": [event("a/b/write", "Succeeded", json!({}))], "nextLink": next }))),
    ]);
    let out = read(&src, None).await;
    assert_eq!(out.rows.len(), 2);
    assert!(out.all_complete() && out.is_complete(&SUB.to_uppercase()));
    let paths = src.paths();
    assert_eq!(paths.len(), 2);
    assert!(paths[0].ends_with("$filter=eventTimestamp%20ge%20%272026-06-01T00%3A00%3A00Z%27"), "{}", paths[0]);
}

#[tokio::test]
async fn an_empty_window_is_a_complete_read() {
    let src = ArmScript::new(vec![("eventtypes", Ok(json!({ "value": [] })))]);
    let out = read(&src, None).await;
    assert!(out.rows.is_empty() && out.all_complete());
}

#[tokio::test]
async fn incomplete_reads_are_never_reported_complete() {
    let foreign = ArmScript::new(vec![(
        "eventtypes",
        Ok(json!({ "value": [], "nextLink": "https://attacker.example.invalid/subscriptions/x" })),
    )]);
    let looping = ArmScript::new(vec![(
        "eventtypes",
        Ok(json!({ "value": [], "nextLink": format!("{ARM_BASE_URL}/subscriptions/{SUB}/eventtypes?p=n") })),
    )]);
    for src in [&foreign, &looping] {
        assert_eq!(read(src, None).await.subscriptions.get(SUB), Some(&DirectReadState::Truncated));
    }
    assert_eq!(foreign.paths().len(), 1);
    assert_eq!(looping.paths().len(), MAX_ACTIVITY_LOG_PAGES);

    for (reply, reason) in [
        (Err(String::from("http 403: principal user@example.invalid denied")), "http_403"),
        (Ok(json!({ "error": "x" })), "malformed_response"),
    ] {
        let src = ArmScript::new(vec![("eventtypes", reply)]);
        let out = read(&src, None).await;
        assert_eq!(out.first_error().as_deref(), Some(reason));
        assert!(!out.all_complete());
    }
    assert!(!DirectActivityRead::default().all_complete());
}

#[tokio::test]
async fn an_authorized_resource_group_scope_is_kept_and_is_not_full_coverage() {
    let src = ArmScript::new(vec![("eventtypes", Ok(json!({ "value": [event("a/b/write", "Succeeded", json!({}))] })))]);
    let out = read(&src, Some(vec![String::from("rg-a"), String::from("rg-b")])).await;
    assert_eq!(out.subscriptions.get(SUB), Some(&DirectReadState::Scoped));
    assert_eq!(out.rows.len(), 1);
    assert!(src.paths()[0].contains("resourceGroupName%20eq%20%27rg-a%27%20or%20"));

    let injected = ArmScript::new(vec![]);
    let out = read(&injected, Some(vec![String::from("rg' or 1 eq 1")])).await;
    assert_eq!(out.first_error().as_deref(), Some("invalid_resource_group_scope"));
    assert!(injected.paths().is_empty());
}

#[test]
fn window_covers_restarts_and_overlaps_previous_reads() {
    assert_eq!(window_start_ms(T0, None), T0 - MAX_LOOKBACK_MS);
    assert_eq!(window_start_ms(T0, Some(T0 - 300_000)), T0 - MIN_LOOKBACK_MS - 300_000);
    assert_eq!(window_start_ms(T0, Some(0)), T0 - MAX_LOOKBACK_MS);
    assert_eq!(window_start_ms(T0, Some(T0 + 60_000)), T0 - MIN_LOOKBACK_MS);
}

const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
const GRANT: &str = "Microsoft.Authorization/roleAssignments/write";

/// One lifecycle record as Azure writes it: only the opening record carries the request body.
fn record(op: &str, status: &str, second: u32, ids: (&str, &str), body: Option<Value>) -> Value {
    let mut e = event(op, status, json!({}));
    e["eventTimestamp"] = json!(format!("2026-06-01T00:00:{second:02}.1234567Z"));
    e["eventDataId"] = json!(format!("{status}-{second}-{}", ids.1));
    e["correlationId"] = json!(ids.0);
    e["operationId"] = json!(ids.1);
    e["properties"] = match body {
        Some(b) => json!({ "requestbody": b.to_string(), "secretNote": "must-not-survive" }),
        None => json!({ "statusCode": "Created" }),
    };
    e
}

fn grant(role: &str) -> Option<Value> {
    Some(json!({ "properties": {
        "roleDefinitionId": format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleDefinitions/{role}"),
        "principalId": "p-1", "description": "must-not-survive"
    }}))
}

#[tokio::test]
async fn request_details_reach_the_final_record_across_pages_and_operation_ids() {
    let next = format!("{ARM_BASE_URL}/subscriptions/{SUB}/providers/page2?$skipToken=abc");
    // Azure returns the newest records first, so the end can come one page before the start.
    let first = json!({ "value": [
        record(GRANT, "Succeeded", 9, ("c-1", "o-late"), None),
        record(GRANT, "Succeeded", 5, ("c-2", "o-2"), None),
    ], "nextLink": next });
    let second = json!({ "value": [
        record(GRANT, "Accepted", 3, ("c-1", "o-1"), None),
        record(GRANT, "Started", 2, ("c-1", "o-1"), grant(OWNER)),
        record(GRANT, "Started", 1, ("c-2", "o-2"), grant(READER)),
    ] });
    let src = ArmScript::new(vec![("page2", Ok(second)), ("eventtypes", Ok(first))]);
    let out = read(&src, None).await;
    assert_eq!(out.rows.len(), 2, "one row per finished operation");
    assert!(!out.rows.iter().any(|r| r.to_string().contains("must-not-survive")));
    let roles: Vec<String> =
        map_activity_rows_to_arm_events(&out.rows, T0).into_iter().map(|e| e.role_definition).collect();
    assert_eq!(roles, vec![OWNER.to_string(), READER.to_string()]);
}

#[test]
fn a_request_is_never_borrowed_from_another_operation() {
    let build = |events: Vec<Value>| {
        let mut b = ActivityRowBuilder::new(SUB);
        events.iter().for_each(|e| b.push(e));
        map_activity_rows_to_arm_events(&b.finish(), T0).into_iter().map(|e| e.role_definition).collect::<Vec<_>>()
    };
    let end = |second, ids| record(GRANT, "Succeeded", second, ids, None);
    // Another correlation id, another resource, or a request that began after the end.
    assert_eq!(build(vec![record(GRANT, "Started", 1, ("c-9", "o-9"), grant(OWNER)), end(2, ("c-1", "o-1"))]), vec![""]);
    let mut other = record(GRANT, "Started", 1, ("c-1", "o-1"), grant(OWNER));
    other["resourceId"] = json!("/subscriptions/x/other");
    assert_eq!(build(vec![other, end(2, ("c-1", "o-1"))]), vec![""]);
    assert_eq!(build(vec![record(GRANT, "Started", 8, ("c-1", "o-8"), grant(OWNER)), end(2, ("c-1", "o-1"))]), vec![""]);
    // Two writes under one correlation id keep their own request.
    let two = vec![
        record(GRANT, "Started", 1, ("c-1", "o-1"), grant(OWNER)),
        record(GRANT, "Started", 2, ("c-1", "o-2"), grant(READER)),
        end(3, ("c-1", "o-1")),
        end(4, ("c-1", "o-2")),
    ];
    assert_eq!(build(two), vec![OWNER, READER]);
}
