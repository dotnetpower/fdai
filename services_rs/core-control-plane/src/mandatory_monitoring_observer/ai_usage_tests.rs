// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! AI usage jumps judged from platform metrics, without any network.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    MandatoryControlFinding, MandatoryEvaluationStatus as Status, MandatoryMonitoringPolicy, MandatoryMonitoringReport,
};
use fdai_http_runtime::serde_json::{json, Value};

use super::super::collectors::{format_iso_utc, ARG_AI_ACCOUNTS_KQL, LA_AOAI_15M_KQL};
use super::super::source_windows::same_query;
use super::super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource, SourceFuture};
use super::super::{MandatoryCollectionConfig, MandatoryMonitoringObserverConfig, MandatoryMonitoringObserverState};

/// 2026-06-01T00:00:00Z
const T0: i64 = 1_780_272_000_000;
const QUARTER: i64 = 15 * 60_000;
const HOUR: i64 = 4 * QUARTER;
const DAY: i64 = 24 * HOUR;
const ACCOUNT: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai-1";

/// quarter -> (tokens, requests, 401, 429)
type Use = BTreeMap<i64, (u64, u64, u64, u64)>;

#[derive(Default)]
struct Azure {
    created: i64,
    usage: Mutex<Use>,
    logs: Mutex<Vec<Value>>,
    refused: Mutex<bool>,
}

impl Azure {
    fn new(created: i64) -> Arc<Self> {
        Arc::new(Self { created, ..Self::default() })
    }
    fn used(&self, at: i64, tokens: u64, requests: u64, e401: u64, e429: u64) {
        self.usage.lock().unwrap().insert(at, (tokens, requests, e401, e429));
    }
    fn every_quarter(&self, from: i64, until: i64, tokens: u64, requests: u64) {
        let mut at = from;
        while at < until {
            self.used(at, tokens, requests, 0, 0);
            at += QUARTER;
        }
    }
    fn metrics(&self, path: &str) -> Value {
        let span = path.split("timespan=").nth(1).unwrap().split('&').next().unwrap();
        let (from, until) = span.split_once('/').unwrap();
        let usage = self.usage.lock().unwrap();
        let points = |value: &dyn Fn(&(u64, u64, u64, u64)) -> u64| -> Value {
            usage
                .iter()
                .map(|(at, u)| (format_iso_utc(*at), value(u)))
                .filter(|(at, _)| at.as_str() >= from && at.as_str() < until)
                .map(|(at, v)| json!({"timeStamp": at, "total": v}))
                .collect()
        };
        if path.contains("$filter=StatusCode") {
            let code = |c: &str, v: &dyn Fn(&(u64, u64, u64, u64)) -> u64| {
                json!({"metadatavalues": [{"name": {"value": "statuscode"}, "value": c}], "data": points(v)})
            };
            return json!({"value": [{"name": {"value": "ModelRequests"},
                "timeseries": [code("401", &|u| u.2), code("429", &|u| u.3)]}]});
        }
        json!({"value": [
            {"name": {"value": "TotalTokens"}, "timeseries": [{"data": points(&|u| u.0)}]},
            {"name": {"value": "ModelRequests"}, "timeseries": [{"data": points(&|u| u.1)}]},
        ]})
    }
}

impl MandatoryTelemetrySource for Azure {
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], kql: &'a str) -> SourceFuture<'a, Vec<Value>> {
        let rows = if kql == ARG_AI_ACCOUNTS_KQL {
            vec![json!({"id": ACCOUNT, "subscriptionId": "sub-1", "created": format_iso_utc(self.created)})]
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(rows) })
    }
    fn query_log_analytics<'a>(&'a self, _w: &'a str, kql: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        let rows = if same_query(LA_AOAI_15M_KQL, kql) { self.logs.lock().unwrap().clone() } else { Vec::new() };
        Box::pin(async move { Ok(rows) })
    }
    fn arm_get<'a>(&'a self, p: &'a str) -> SourceFuture<'a, Value> {
        let answer = if *self.refused.lock().unwrap() {
            Err(String::from("http_403"))
        } else if p.contains("timespan=") {
            Ok(self.metrics(p))
        } else {
            Ok(json!({"value": []}))
        };
        Box::pin(async move { answer })
    }
    fn arm_list_appsettings<'a>(&'a self, _r: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn kudu_get<'a>(&'a self, _r: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async move { Ok(json!([])) })
    }
}

fn observer(src: &Arc<Azure>) -> MandatoryMonitoringObserverState {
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
        subscriptions: vec![String::from("sub-1")],
        workspace_ids: vec![String::from("ws-1")],
        ..MandatoryCollectionConfig::default()
    })
    .with_telemetry_source(src.clone())
}

fn jumps(report: &MandatoryMonitoringReport) -> Vec<&MandatoryControlFinding> {
    report
        .findings
        .iter()
        .filter(|f| f.control_id == "fdai.mon.ex-10" && f.status == Status::Violated)
        .collect()
}

/// Judges once, a few minutes after `quarter_end`.
async fn judge(state: &MandatoryMonitoringObserverState, src: &Arc<Azure>, quarter_end: i64) -> MandatoryMonitoringReport {
    state.run_baseline_lane_with(src.as_ref(), quarter_end + 7 * 60_000).await.expect("report")
}

#[tokio::test]
async fn a_jump_is_found_without_request_logs_from_the_first_read_and_reported_once() {
    let src = Azure::new(T0 - 40 * DAY);
    src.every_quarter(T0 - 20 * DAY, T0, 10_000, 20);
    src.used(T0 - QUARTER, 60_000, 25, 0, 0);
    let state = observer(&src);
    let report = judge(&state, &src, T0).await;
    let found = jumps(&report);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].event_time_ms, found[0].target_resource.as_str()), (T0 - QUARTER, ACCOUNT));
    // What cannot be seen without request logs is said.
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-10"
        && f.status == Status::Abstained
        && f.evidence.iter().any(|e| e.contains("no_ai_request_logs"))));

    // The same jump goes on: nothing new. It doubles: that is news.
    src.used(T0, 65_000, 25, 0, 0);
    assert!(jumps(&judge(&state, &src, T0 + QUARTER).await).is_empty());
    src.used(T0 + QUARTER, 140_000, 25, 0, 0);
    assert_eq!(jumps(&judge(&state, &src, T0 + 2 * QUARTER).await).len(), 1);
    // After hours of ordinary use the next jump is a new one.
    src.every_quarter(T0 + 2 * QUARTER, T0 + 4 * HOUR, 10_000, 20);
    assert!(jumps(&judge(&state, &src, T0 + 4 * HOUR).await).is_empty());
    src.used(T0 + 4 * HOUR, 60_000, 20, 0, 0);
    assert_eq!(jumps(&judge(&state, &src, T0 + 4 * HOUR + QUARTER).await).len(), 1);
}

#[tokio::test]
async fn an_idle_account_that_wakes_up_is_a_jump_but_a_new_account_has_no_baseline() {
    let idle = Azure::new(T0 - 40 * DAY);
    idle.used(T0 - QUARTER, 90_000, 30, 0, 0);
    assert_eq!(jumps(&judge(&observer(&idle), &idle, T0).await).len(), 1);

    let new = Azure::new(T0 - 2 * DAY);
    new.used(T0 - QUARTER, 90_000, 30, 0, 0);
    assert!(jumps(&judge(&observer(&new), &new, T0).await).is_empty());
    // Refused calls need no baseline.
    new.used(T0, 0, 30, 18, 7);
    let state = observer(&new);
    let report = judge(&state, &new, T0 + QUARTER).await;
    assert_eq!(jumps(&report).len(), 1);
    assert!(jumps(&report)[0].evidence.contains(&String::from("http_401=18")));
}

#[tokio::test]
async fn a_jump_during_an_outage_is_judged_later() {
    let src = Azure::new(T0 - 40 * DAY);
    src.every_quarter(T0 - 20 * DAY, T0 + DAY, 10_000, 20);
    let state = observer(&src);
    assert!(jumps(&judge(&state, &src, T0).await).is_empty());
    src.used(T0 + 5 * HOUR, 80_000, 20, 0, 0);
    *src.refused.lock().unwrap() = true;
    let unread = judge(&state, &src, T0 + 6 * HOUR).await;
    assert!(jumps(&unread).is_empty());
    assert!(unread.findings.iter().any(|f| f.control_id == "fdai.mon.ex-10" && f.status == Status::Abstained));
    *src.refused.lock().unwrap() = false;
    let report = judge(&state, &src, T0 + 10 * HOUR).await;
    let found = jumps(&report);
    assert_eq!(found.iter().map(|f| f.event_time_ms).collect::<Vec<_>>(), [T0 + 5 * HOUR]);
}

#[tokio::test]
async fn request_logs_add_refused_calls_that_metrics_do_not_count() {
    let src = Azure::new(T0 - 40 * DAY);
    src.every_quarter(T0 - 20 * DAY, T0, 10_000, 20);
    src.logs.lock().unwrap().push(json!({
        "ResourceId": ACCOUNT, "SubscriptionId": "sub-1", "CallerIp": "203.0.113.7", "Caller": "",
        "WindowStart": format_iso_utc(T0 - QUARTER), "LastTime": format_iso_utc(T0 - QUARTER + 60_000),
        "Requests": 45, "E401": 40, "E429": 0,
    }));
    let state = observer(&src);
    let report = judge(&state, &src, T0).await;
    assert_eq!(jumps(&report).len(), 1, "{:?}", jumps(&report));
    assert!(!report.findings.iter().any(|f| f.evidence.iter().any(|e| e.contains("no_ai_request_logs"))));
}

/// Replays recorded metrics of a real account: `{"TotalTokens": {quarter: n}, "ModelRequests": {…}, "Refused": {…}}`.
#[tokio::test]
#[ignore = "needs recorded metrics in FDAI_AI_METRICS_REPLAY"]
async fn replay_recorded_metrics() {
    let Ok(path) = std::env::var("FDAI_AI_METRICS_REPLAY") else {
        return println!("skipped: FDAI_AI_METRICS_REPLAY is not set");
    };
    let recorded: Value = fdai_http_runtime::serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let of = |name: &str, q: &str| recorded[name][q].as_f64().unwrap_or(0.0) as u64;
    let mut quarters: Vec<&String> = recorded["TotalTokens"].as_object().unwrap().keys().collect();
    quarters.sort_by_key(|q| q.parse::<i64>().unwrap());
    let first = quarters[0].parse::<i64>().unwrap() * 900_000;
    let src = Azure::new(first);
    for q in &quarters {
        src.used(q.parse::<i64>().unwrap() * 900_000, of("TotalTokens", q), of("ModelRequests", q), 0, of("Refused", q));
    }
    let last = quarters.last().unwrap().parse::<i64>().unwrap() * 900_000;
    let state = observer(&src);
    let (mut at, mut alerts) = (first + 15 * DAY, 0);
    while at <= last {
        let report = judge(&state, &src, at).await;
        for f in jumps(&report) {
            alerts += 1;
            println!("{} {:?}", format_iso_utc(f.event_time_ms), &f.evidence[..4]);
        }
        at += DAY / 2;
    }
    println!("alerts={alerts} days={}", (last - first) / DAY - 15);
}
