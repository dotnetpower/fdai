// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::super::collectors::map_directory_audit_rows;
use super::super::lanes::LANE_FAST;
use super::super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource, SourceFuture};
use super::super::*;
use super::*;
use std::sync::Mutex;

fn target(sub: &str, groups: Option<&[&str]>) -> DirectReadTarget {
    DirectReadTarget {
        subscription_id: sub.to_string(),
        resource_groups: groups.map(|g| g.iter().map(|s| (*s).to_string()).collect()),
    }
}

/// Serves the Activity Log per subscription; everything else is empty.
#[derive(Default)]
struct ArmSource {
    activity: Mutex<BTreeMap<String, Result<Value, String>>>,
    la_activity: Mutex<Vec<Value>>,
    ai_resource: Mutex<Option<Value>>,
    la_subscriptions: Mutex<Vec<Value>>,
}

impl MandatoryTelemetrySource for ArmSource {
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], _k: &'a str) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn query_log_analytics<'a>(&'a self, _w: &'a str, kql: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        let rows = if super::super::source_windows::same_query(super::super::collectors::LA_AZURE_ACTIVITY_10M_KQL, kql) {
            self.la_activity.lock().unwrap().clone()
        } else if kql == super::super::collectors::LA_AZURE_ACTIVITY_SUBSCRIPTIONS_KQL {
            self.la_subscriptions.lock().unwrap().clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(rows) })
    }
    fn arm_get<'a>(&'a self, p: &'a str) -> SourceFuture<'a, Value> {
        let sub = p.trim_start_matches("/subscriptions/").split('/').next().unwrap_or("");
        if p.contains("Microsoft.CognitiveServices") || p.contains("microsoft.cognitiveservices") {
            let r = self.ai_resource.lock().unwrap().clone().ok_or_else(|| String::from("http 404"));
            return Box::pin(async move { r });
        }
        let r = self.activity.lock().unwrap().get(sub).cloned().unwrap_or_else(|| Ok(json!({"value": []})));
        Box::pin(async move { r })
    }
    fn arm_list_appsettings<'a>(&'a self, _r: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn kudu_get<'a>(&'a self, _r: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!([])) })
    }
}

fn observer(src: &Arc<ArmSource>, subs: &[&str], direct: bool) -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: true,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: None,
    })
    .with_collection_config(MandatoryCollectionConfig {
        subscriptions: subs.iter().map(|s| (*s).to_string()).collect(),
        workspace_ids: vec![String::from("ws-1")],
        activity_log_direct: direct,
        ..MandatoryCollectionConfig::default()
    })
    .with_telemetry_source(Arc::clone(src) as Arc<dyn MandatoryTelemetrySource>)
}

fn role_assignment_event(now: i64) -> Value {
    json!({
        "eventDataId": "evt-1",
        "eventTimestamp": super::super::collectors::format_iso_utc(now - 60_000),
        "caller": "someone@example.com",
        "httpRequest": {"clientIpAddress": "203.0.113.9"},
        "operationName": {"value": "Microsoft.Authorization/roleAssignments/write"},
        "status": {"value": "Succeeded"},
        "subStatus": {"value": "Created"},
        "resourceId": "/subscriptions/sub-1/providers/Microsoft.Authorization/roleAssignments/a1",
        "properties": {"requestbody": "{\"properties\":{\"roleDefinitionId\":\"/x/8e3af657-a8ff-443c-a75c-2fe8c4bcb635\"}}"}
    })
}

#[test]
fn saved_scope_adds_subscriptions_and_never_widens_a_narrow_one() {
    let env = [String::from("SUB-1"), String::from("sub-2")];
    let saved = [
        (String::from("sub-2"), Some(vec![String::from("rg-a")])),
        (String::from("sub-3"), None),
        (String::from("sub-1"), None),
    ];
    let out = merge_scopes(&env, &saved, |_| Ok(None));
    assert_eq!(out, vec![target("sub-1", None), target("sub-2", Some(&["rg-a"])), target("sub-3", None)]);

    // The environment restriction applies to every subscription and fails closed.
    let out = merge_scopes(&env, &[], |s| {
        if s == "sub-1" { Ok(Some(vec![String::from("rg-env")])) } else { Err(String::from("unmatched")) }
    });
    assert_eq!(out[0], target("sub-1", Some(&["rg-env"])));
    assert!(out[1].resource_groups.as_ref().is_some_and(|g| !g.is_empty()), "must not become the whole subscription");
}

#[test]
fn overlay_covers_only_complete_reads() {
    let stored = ActivityLogCoverageReport {
        evaluated_at_ms: 1,
        subscriptions: ["a", "b", "c"]
            .iter()
            .map(|s| ActivityLogSubscriptionCoverage {
                subscription_id: (*s).to_string(),
                state: if *s == "c" { ActivityLogCoverageState::Covered } else { ActivityLogCoverageState::Unrouted },
                workspace_resource_ids: Vec::new(),
                detail: String::from("no_workspace"),
            })
            .collect(),
    };
    let read = BTreeMap::from([
        (String::from("a"), DirectReadState::Complete),
        (String::from("b"), DirectReadState::Truncated),
        (String::from("c"), DirectReadState::Failed(String::from("http_403"))),
        (String::from("d"), DirectReadState::Scoped),
    ]);
    let out = overlay_direct_coverage(Some(&stored), &read, 5).unwrap();
    let state = |s: &str| out.subscriptions.iter().find(|e| e.subscription_id == s).unwrap().state;
    assert_eq!(state("a"), ActivityLogCoverageState::CoveredDirect);
    assert_eq!(state("b"), ActivityLogCoverageState::Unrouted);
    assert_eq!(state("c"), ActivityLogCoverageState::Covered, "the workspace still has this log");
    assert_eq!(state("d"), ActivityLogCoverageState::ScopedDirect);
    assert_eq!(overlay_direct_coverage(None, &BTreeMap::new(), 5), None);
}

#[tokio::test]
async fn quiet_subscription_is_compliant_only_after_a_complete_direct_read() {
    let src = Arc::new(ArmSource::default());
    let now = current_unix_ms();

    let report = observer(&src, &["sub-1"], true).run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(report.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Compliant);

    let report = observer(&src, &["sub-1"], false).run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(report.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Unobserved);

    // One unreadable subscription out of two: nobody may claim that nothing happened.
    src.activity.lock().unwrap().insert(String::from("sub-2"), Err(String::from("http 403 denied for x@example.com")));
    let st = observer(&src, &["sub-1", "sub-2"], true);
    let report = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(report.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Abstained);
    assert_eq!(report.control_statuses["fdai.mon.al-02"], MandatoryEvaluationStatus::Unobserved);
    assert!(report.findings.iter().any(|f| f.status == MandatoryEvaluationStatus::Abstained && f.subscription_id == "sub-2"));
    let direct = st.current_direct_read().await.unwrap().status;
    assert_eq!((direct.subscriptions_ok, direct.subscriptions_total), (1, 2));
    assert_eq!(direct.last_success_ms, None);
    assert_eq!(direct.last_error.as_deref(), Some("http_403"));
    let lanes = st.lane_status.read().await;
    assert!(!format!("{:?}", lanes[LANE_FAST].source_errors).contains("example.com"));
}

#[tokio::test]
async fn a_scope_of_resource_groups_is_judged_and_the_workspace_completes_it() {
    let src = Arc::new(ArmSource::default());
    let now = current_unix_ms();
    let scoped = || async {
        let st = observer(&src, &["sub-1"], true);
        *st.saved_scopes.write().await = (now, vec![(String::from("sub-1"), Some(vec![String::from("rg-a")]))]);
        st
    };
    let st = scoped().await;
    let report = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(report.control_statuses["fdai.mon.al-02"], MandatoryEvaluationStatus::Compliant);
    assert_eq!(report.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Abstained, "the rest of the subscription is unseen");
    let status = st.current_direct_read().await.unwrap().status;
    assert_eq!((status.subscriptions_ok, status.subscriptions_scoped, status.subscriptions_total), (0, 1, 1));

    src.la_subscriptions.lock().unwrap().push(json!({ "SubscriptionId": "SUB-1" }));
    let st = scoped().await;
    let report = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(report.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Compliant);
    assert!(st.current_direct_read().await.unwrap().status.all_ok());
}

#[tokio::test]
async fn an_event_seen_through_both_paths_is_detected_once() {
    let src = Arc::new(ArmSource::default());
    let now = current_unix_ms();
    let event = role_assignment_event(now);
    let la_row = super::super::activity_log_direct::activity_event_to_row(&event, "sub-1").unwrap();
    src.activity.lock().unwrap().insert(String::from("sub-1"), Ok(json!({"value": [event]})));
    src.la_activity.lock().unwrap().push(la_row);

    let st = observer(&src, &["sub-1"], true);
    let first = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    let hits = |r: &MandatoryMonitoringReport| {
        r.findings.iter().filter(|f| f.status == MandatoryEvaluationStatus::Violated && f.control_id.contains(".al-")).count()
    };
    assert_eq!(hits(&first), 1, "{:?}", first.findings);
    assert_eq!(st.rolling_arm_events.read().await.len(), 1);
    // The next pull overlaps the window and returns the same event again.
    let second = st.run_fast_lane_with(src.as_ref(), now + 300_000).await.unwrap();
    assert_eq!(hits(&second), 0);
}

#[tokio::test]
async fn another_lane_does_not_erase_activity_log_results() {
    let src = Arc::new(ArmSource::default());
    let st = observer(&src, &["sub-1"], true);
    st.run_fast_lane_with(src.as_ref(), current_unix_ms()).await.unwrap();
    let other = st.evaluate_cycle(MandatoryEvaluationRequest::default()).await;
    assert_eq!(other.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Unobserved);

    let current = st.current_report().await.unwrap();
    assert_eq!(current.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Compliant);

    // An old result is not evidence about now.
    for (_, at) in st.control_results.write().await.values_mut() {
        *at -= 3_600_000;
    }
    let stale = st.current_report().await.unwrap();
    assert_eq!(stale.control_statuses["fdai.mon.al-01"], MandatoryEvaluationStatus::Unobserved);
}

#[test]
fn directory_audit_rows_keep_role_subject_and_skip_application_changes() {
    let role_change = json!([
        {"id": "u-1", "type": "User", "userPrincipalName": "new.admin@example.com",
         "modifiedProperties": [{"displayName": "Role.DisplayName", "newValue": "\"Global Administrator\""}]}
    ]);
    let pim = json!([
        {"id": "r-1", "type": "Role", "displayName": "Security Administrator"},
        {"id": "u-2", "type": "User", "displayName": "Person Two"}
    ]);
    let row = |op: &str, targets: &Value| {
        json!({"TimeGenerated": "2026-06-01T00:00:00Z", "OperationName": op, "Result": "success",
               "Actor": "boss@example.com", "TargetId": "first", "TargetName": "First", "Targets": targets.to_string()})
    };
    let rows = [
        row("Add member to role", &role_change),
        row("Add eligible member to role in PIM completed (permanent)", &pim),
        json!({"OperationName": "Set federation settings on domain", "TargetId": "d", "TargetName": "example.com", "Targets": ""}),
        row("Consent to application", &json!([])),
    ];
    let out = map_directory_audit_rows(&rows, 0);
    assert_eq!(out.len(), 3);
    assert_eq!((out[0].role_name.trim_matches('"'), out[0].target_name.as_str()), ("Global Administrator", "new.admin@example.com"));
    assert_eq!((out[1].role_name.as_str(), out[1].target_id.as_str()), ("Security Administrator", "u-2"));
    assert_eq!(out[2].target_name, "example.com");
    let (_, sp) = super::super::collectors::map_audit_rows(&rows, 0);
    assert_eq!(sp.len(), 1, "directory changes must not reach the service principal rule");
}

#[tokio::test]
async fn alert_intake_status_names_the_path_and_the_reason() {
    use super::super::alert_intake::{AlertIntakeConfig, AlertIntakeSettings};
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::AlertIntakeMode;
    let src = Arc::new(ArmSource::default());
    let with = |event_hub, local_venue| observer(&src, &[], true).with_alert_intake(AlertIntakeSettings { event_hub, local_venue });

    let s = with(Ok(None), true).alert_intake_status().await;
    assert_eq!((s.mode, s.local_venue, s.connected), (AlertIntakeMode::None, true, false));

    let cfg = AlertIntakeConfig { bootstrap: String::from("ns.servicebus.windows.net:9093"), topic: String::from("t") };
    let st = with(Ok(Some(cfg)), false);
    assert!(!st.alert_intake_status().await.connected);
    st.alert_intake.write().await.last_poll_ok_ms = Some(current_unix_ms());
    assert!(st.alert_intake_status().await.connected);

    let s = with(Err(String::from("alert_intake_topic_is_invalid")), false).alert_intake_status().await;
    assert_eq!(s.last_error.as_deref(), Some("alert_intake_topic_is_invalid"));
    assert!(!s.connected);
}

#[tokio::test]
async fn a_directly_read_subscription_is_not_reported_as_a_routing_gap() {
    let src = Arc::new(ArmSource::default());
    let st = observer(&src, &["sub-1"], true);
    let unrouted = ActivityLogCoverageReport {
        evaluated_at_ms: 1,
        subscriptions: vec![ActivityLogSubscriptionCoverage {
            subscription_id: String::from("sub-1"),
            state: ActivityLogCoverageState::Unrouted,
            workspace_resource_ids: Vec::new(),
            detail: String::new(),
        }],
    };
    st.run_fast_lane_with(src.as_ref(), current_unix_ms()).await.unwrap();
    st.store_activity_log_coverage(unrouted.clone(), 1).await;
    assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 0);
    let stored = st.coverage.read().await.report.clone().unwrap();
    assert_eq!(stored.subscriptions[0].state, ActivityLogCoverageState::Unrouted, "routing facts stay visible");

    // Without a direct read the same gap is worth one alert.
    let st = observer(&src, &["sub-1"], false);
    st.store_activity_log_coverage(unrouted, 1).await;
    assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 1);
}

#[tokio::test]
async fn unchanged_configuration_is_compliant_only_after_a_comparison() {
    let src = Arc::new(ArmSource::default());
    let st = observer(&src, &["sub-1"], true);
    let now = current_unix_ms();
    let first = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    assert_eq!(first.control_statuses["fdai.mon.pq-02"], MandatoryEvaluationStatus::Unobserved, "no earlier snapshot");
    let second = st.run_fast_lane_with(src.as_ref(), now + 300_000).await.unwrap();
    assert_eq!(second.control_statuses["fdai.mon.pq-02"], MandatoryEvaluationStatus::Compliant);
}

#[tokio::test]
async fn details_that_arrive_late_are_judged_once() {
    let src = Arc::new(ArmSource::default());
    let now = current_unix_ms();
    let full = role_assignment_event(now);
    let mut bare = full.clone();
    bare["properties"] = json!({"statusCode": "Created"});
    let st = observer(&src, &["sub-1"], true);
    let statuses = |r: &MandatoryMonitoringReport| {
        r.findings.iter().filter(|f| f.control_id == "fdai.mon.al-06").map(|f| f.status).collect::<Vec<_>>()
    };
    for (event, expected) in [
        (&bare, vec![MandatoryEvaluationStatus::Abstained]),
        (&full, vec![MandatoryEvaluationStatus::Violated]),
        (&full, vec![]),
        // The empty copy never replaces the detailed one.
        (&bare, vec![]),
    ] {
        src.activity.lock().unwrap().insert(String::from("sub-1"), Ok(json!({"value": [event]})));
        let report = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
        assert_eq!(statuses(&report), expected);
        assert_eq!(st.rolling_arm_events.read().await.len(), 1);
    }
}

#[tokio::test]
async fn ai_writes_without_a_request_are_judged_from_the_resource() {
    let now = current_unix_ms();
    let account = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai";
    let mut event = role_assignment_event(now);
    event["operationName"]["value"] = json!("Microsoft.CognitiveServices/accounts/deployments/write");
    event["resourceId"] = json!(format!("{account}/deployments/chat"));
    event["properties"] = json!({"statusCode": "Created"});
    let deployment = |capacity: u64| {
        json!({"sku": {"name": "Standard", "capacity": capacity}, "properties": {"model": {"name": "gpt-4o-mini"}}})
    };
    for (resource, expected) in [
        (Some(deployment(10)), vec![]),
        (Some(deployment(500)), vec![MandatoryEvaluationStatus::Violated]),
        (None, vec![MandatoryEvaluationStatus::Abstained]),
    ] {
        let src = Arc::new(ArmSource::default());
        src.activity.lock().unwrap().insert(String::from("sub-1"), Ok(json!({"value": [event.clone()]})));
        *src.ai_resource.lock().unwrap() = resource;
        let mut st = observer(&src, &["sub-1"], true);
        Arc::make_mut(&mut st.config).policy.approved_aoai_model_max_capacity.insert(String::from("gpt-4o-mini"), 50);
        let report = st.run_fast_lane_with(src.as_ref(), now).await.unwrap();
        let got: Vec<_> =
            report.findings.iter().filter(|f| f.control_id == "fdai.mon.al-20").map(|f| f.status).collect();
        assert_eq!(got, expected, "{:?}", report.findings);
    }
}

#[test]
fn signatures_yield_only_while_the_controls_really_read() {
    let now = 100 * 60_000;
    let minutes = |m: i64| Some(now - m * 60_000);
    assert!(is_judged_at(minutes(5), minutes(90), now));
    assert!(!is_judged_at(minutes(21), minutes(90), now), "the reads stopped");
    assert!(is_judged_at(None, minutes(2), now), "the first read is still to come");
    assert!(!is_judged_at(None, minutes(11), now), "it never came");
    assert!(!is_judged_at(None, None, now), "the controls are off");

    let read = BTreeMap::from([
        (String::from("judged-complete"), DirectReadState::Complete),
        (String::from("judged-scoped"), DirectReadState::Scoped),
        (String::from("judged-failed"), DirectReadState::Failed(String::from("http_403"))),
        (String::from("judged-truncated"), DirectReadState::Truncated),
    ]);
    remember_judged_subscriptions(&read, current_unix_ms());
    let judged = JUDGED_SUBSCRIPTIONS.lock().unwrap().clone();
    assert!(judged.contains_key("judged-complete") && judged.contains_key("judged-scoped"));
    assert!(!judged.contains_key("judged-failed") && !judged.contains_key("judged-truncated"));
    assert!(controls_judge_subscription("JUDGED-Complete"));
}

/// The log observer reads the last half hour right after a start. Its signatures reported every role of
/// that time as an administrator role, because the controls first waited for their saved state.
#[tokio::test]
async fn the_controls_count_as_judging_from_the_start_and_not_after_the_saved_state() {
    // Nothing waits here, so the work in the background has not begun yet.
    observer(&Arc::new(ArmSource::default()), &["sub-1"], true).spawn_background_lanes_if_enabled();
    let is_judged = controls_judge_subscription("not-read-yet");
    JUDGING_SINCE_MS.store(0, Ordering::Relaxed);
    assert!(is_judged);
}
