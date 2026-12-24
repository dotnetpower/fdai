//! Mock-source tests for the live Mandatory 35-Control lanes (no network, no Azure).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, AppServiceTrafficSample, KeyVaultAccessSample,
    MandatoryArmEvent, MandatoryEvaluationStatus, MandatoryMonitoringInput,
    MandatoryMonitoringPolicy, MandatoryPriority, MandatoryRolloutMode, SpSignInSample,
};
use fdai_http_runtime::serde_json::{json, Value};

use super::baselines::{kst_day_index, KstHourBaselineStore, LearnedIdentityBaselines, DAY_MS};
use super::collectors::{
    build_arg_security_snapshots, clamp_kudu_interval_secs, derive_caller_attributions,
    format_iso_utc, last_complete_quarter_window, ArgFastLaneRows, ARG_WEB_SITES_HOSTS_KQL,
    LA_AZURE_ACTIVITY_10M_KQL,
};
use super::lanes::{decode_arm_ring_blob, encode_arm_ring_blob, LANE_FAST, LANE_KUDU};
use super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource, SourceFuture};
use super::*;

/// 2026-06-01T00:00:00Z (= 09:00 KST, Monday).
const T0: i64 = 1_780_272_000_000;

#[derive(Default)]
struct MockSource {
    arg: Mutex<BTreeMap<String, Result<Vec<Value>, String>>>,
    la: Mutex<BTreeMap<String, Result<Vec<Value>, String>>>,
    kudu: Mutex<BTreeMap<String, Result<Value, String>>>,
    calls: Mutex<Vec<String>>,
}

impl MockSource {
    fn set_arg(&self, kql: &str, rows: Result<Vec<Value>, String>) {
        self.arg.lock().unwrap().insert(kql.to_string(), rows);
    }
    fn set_la(&self, kql: &str, rows: Result<Vec<Value>, String>) {
        self.la.lock().unwrap().insert(kql.to_string(), rows);
    }
    fn set_kudu(&self, path: &str, v: Result<Value, String>) {
        self.kudu.lock().unwrap().insert(path.to_string(), v);
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl MandatoryTelemetrySource for MockSource {
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], kql: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.calls.lock().unwrap().push(String::from("arg"));
        let r = self.arg.lock().unwrap().get(kql).cloned().unwrap_or(Ok(Vec::new()));
        Box::pin(async move { r })
    }
    fn query_log_analytics<'a>(&'a self, _w: &'a str, kql: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.calls.lock().unwrap().push(String::from("la"));
        let r = self.la.lock().unwrap().get(kql).cloned().unwrap_or(Ok(Vec::new()));
        Box::pin(async move { r })
    }
    fn arm_get<'a>(&'a self, p: &'a str) -> SourceFuture<'a, Value> {
        self.calls.lock().unwrap().push(format!("arm_get {p}"));
        Box::pin(async move { Ok(json!({"value": []})) })
    }
    fn arm_list_appsettings<'a>(&'a self, _r: &'a str) -> SourceFuture<'a, Value> {
        self.calls.lock().unwrap().push(String::from("arm_list"));
        Box::pin(async move { Ok(json!({"properties": {"WEBSITE_RUN_FROM_PACKAGE": "1", "SECRET": "x"}})) })
    }
    fn kudu_get<'a>(&'a self, req: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("kudu {} {} {}", req.method(), req.auth_scheme(), req.url()));
        let r = self
            .kudu
            .lock()
            .unwrap()
            .get(req.path())
            .cloned()
            .unwrap_or(Ok(json!([])));
        Box::pin(async move { r })
    }
}

fn cfg(policy: MandatoryMonitoringPolicy) -> MandatoryMonitoringObserverConfig {
    MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: true,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy,
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: Some(String::from("tok")),
    }
}

fn state_with(policy: MandatoryMonitoringPolicy, src: Arc<MockSource>) -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new(cfg(policy))
        .with_collection_config(MandatoryCollectionConfig {
            subscriptions: vec![String::from("sub-1")],
            workspace_id: Some(String::from("ws-1")),
            ..MandatoryCollectionConfig::default()
        })
        .with_telemetry_source(src)
}

const PIP: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Network/publicIPAddresses/pip-rogue";

fn activity_row(ts_iso: &str) -> Value {
    json!({
        "TimeGenerated": ts_iso,
        "SubscriptionId": "sub-1",
        "Caller": "rogue@example.invalid",
        "CallerIpAddress": "203.0.113.7",
        "OperationNameValue": "MICROSOFT.NETWORK/PUBLICIPADDRESSES/WRITE",
        "ResourceId": PIP,
        "ActivityStatusValue": "Success",
    })
}

#[tokio::test]
async fn mock_fast_lane_builds_request_evaluates_and_is_idempotent_with_caller_join() {
    let src = Arc::new(MockSource::default());
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let now = T0 + 5 * 60_000;
    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0 + 60_000))]));

    // Gen 1: seeds ARG snapshot + Activity Log event.
    let r1 = state.run_fast_lane_with(src.as_ref(), now).await.expect("report");
    assert_eq!(r1.total_controls_registered, 35);
    assert_eq!(state.rolling_arm_events_snapshot().await.len(), 1);
    let emitted_1 = state.lane_metrics.read().await.operational_alerts_emitted;

    // Gen 2: identical inputs (overlapping 10m pull) => no duplicate events / dispatch.
    let _r2 = state.run_fast_lane_with(src.as_ref(), now + 1_000).await.expect("report");
    let m2 = state.lane_metrics.read().await.clone();
    assert_eq!(m2.operational_alerts_emitted, emitted_1, "same inputs must not re-dispatch");
    assert!(m2.duplicate_arm_events_dropped >= 1);
    assert_eq!(state.rolling_arm_events_snapshot().await.len(), 1);

    // Gen 3: ARG now shows the new Public IP; caller joined from the rolling ring (G6).
    src.set_arg(
        super::arg_and_kudu::ARG_PUBLIC_IPS_KQL,
        Ok(vec![json!({"id": PIP, "subscriptionId": "sub-1"})]),
    );
    let r3 = state.run_fast_lane_with(src.as_ref(), now + 300_000).await.expect("report");
    assert_eq!(
        r3.control_statuses.get("fdai.mon.pq-02"),
        Some(&MandatoryEvaluationStatus::Violated)
    );
    let pq02 = r3.findings.iter().find(|f| f.control_id == "fdai.mon.pq-02").unwrap();
    assert_eq!(pq02.actor, "rogue@example.invalid");
    assert_eq!(pq02.priority, MandatoryPriority::High);

    let status = state.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
    assert!(status.last_success_ms.is_some());
    assert!(state.live_collection_state().await.0);
}

#[tokio::test]
async fn source_failure_is_isolated_and_never_reported_compliant() {
    let src = Arc::new(MockSource::default());
    src.set_arg(super::arg_and_kudu::ARG_PUBLIC_IPS_KQL, Err(String::from("ARG HTTP 503")));
    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0))]));
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let r = state.run_fast_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
    // Incomplete ARG generation => no snapshot => pq-02 unobserved (never compliant).
    assert_eq!(
        r.control_statuses.get("fdai.mon.pq-02"),
        Some(&MandatoryEvaluationStatus::Unobserved)
    );
    assert!(state.previous_arg_by_sub.read().await.is_empty());
    // Activity Log source still evaluated.
    assert_ne!(
        r.control_statuses.get("fdai.mon.al-01"),
        Some(&MandatoryEvaluationStatus::Unobserved)
    );
    let st = state.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
    assert!(st.source_errors.contains_key("arg_public_ips"));
    assert!(st.sources_ok.iter().any(|s| s == "la_azure_activity_10m"));
}

#[tokio::test]
async fn unconfigured_lane_records_needs_configuration_and_live_flag_false() {
    let src = Arc::new(MockSource::default());
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()))
        .with_telemetry_source(src.clone());
    assert!(!state.live_collection_state().await.0, "false before first success");
    let r = state.run_fast_lane_with(src.as_ref(), T0).await;
    assert!(r.is_none());
    assert!(src.calls().is_empty(), "no calls without subscriptions/workspace");
    let st = state.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
    assert!(st.needs_configuration.contains(&String::from("subscriptions")));
    assert!(st.needs_configuration.contains(&String::from("workspace_id")));
    let readiness = state.build_readiness_report().await;
    assert!(!readiness.live_observer_connected);
    // No telemetry source at all => needs_configuration too.
    let bare = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    assert!(bare.run_lane_once(LANE_FAST).await.is_none());
}

#[test]
fn baseline_buckets_respect_kst_hour_and_day_boundaries_and_abstain_below_14_days() {
    // 14:59:59Z = 23:59:59 KST (hour 23); 15:00Z = 00:00 KST next KST day (hour 0).
    let before = T0 + 14 * 3_600_000 + 59 * 60_000 + 59_000;
    let after = T0 + 15 * 3_600_000;
    assert_eq!(
        fdai_domain_core::subscription_security_shield::mandatory_monitoring::kst_hour_of_day(before),
        23
    );
    assert_eq!(
        fdai_domain_core::subscription_security_shield::mandatory_monitoring::kst_hour_of_day(after),
        0
    );
    assert_eq!(kst_day_index(after), kst_day_index(before) + 1);
    let (ws, we) = last_complete_quarter_window(T0 + 7 * 60_000);
    assert_eq!((ws, we), (T0 - 15 * 60_000, T0));

    let app = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app";
    // 02:00 KST window = 17:00Z previous UTC day.
    let hour2 = T0 - 7 * 3_600_000;
    let mut store = KstHourBaselineStore::default();
    for d in 1..=13 {
        assert!(store.fold(app, "BytesSent", hour2 - d * DAY_MS, 1_000.0));
    }
    assert!(!store.fold(app, "BytesSent", hour2 - DAY_MS, 9.0), "same quarter folds once");
    let b = store.baseline_for(app, "BytesSent", hour2);
    assert_eq!(b.sample_days, 13);
    assert!((b.avg - 1_000.0).abs() < 1e-9);
    // Different hour has no baseline.
    assert_eq!(store.baseline_for(app, "BytesSent", hour2 + 3_600_000).sample_days, 0);

    let mut sample = AppServiceTrafficSample {
        resource_id: String::from(app),
        subscription_id: String::from("sub-1"),
        timestamp_ms: hour2,
        bytes_sent: 50_000,
        ..AppServiceTrafficSample::default()
    };
    store.apply_and_fold_traffic(&mut sample, false);
    assert_eq!(sample.baseline_sample_days, 13);
    assert_eq!(sample.bytes_sent_14d_avg, 1_000);
    let report = evaluate_mandatory_monitoring(
        &MandatoryMonitoringInput {
            now_ms: hour2,
            app_traffic_samples: vec![sample],
            ..MandatoryMonitoringInput::default()
        },
        &MandatoryMonitoringPolicy::default(),
    );
    assert_eq!(
        report.control_statuses.get("fdai.mon.pq-01"),
        Some(&MandatoryEvaluationStatus::Abstained),
        "<14 days must abstain"
    );
    // Current window never contaminates its own baseline; next day sees 14 days.
    let next = store.baseline_for(app, "BytesSent", hour2 + DAY_MS);
    assert_eq!(next.sample_days, 14);
    assert!(!store.take_dirty().is_empty());
}

#[test]
fn learned_identity_baselines_merge_with_seeds_and_set_sample_days() {
    let mut policy = MandatoryMonitoringPolicy::default();
    policy
        .known_ips_by_actor
        .insert(String::from("seed-actor"), [String::from("10.0.0.1")].into_iter().collect());
    let mut learned = LearnedIdentityBaselines::default();
    let sp = SpSignInSample {
        timestamp_ms: T0,
        sp_id: String::from("SP-1"),
        source_ip: String::from("198.51.100.4"),
        ..SpSignInSample::default()
    };
    let kv = KeyVaultAccessSample {
        timestamp_ms: T0,
        vault_id: String::from("/subscriptions/sub-1/providers/Microsoft.KeyVault/vaults/kv1"),
        caller: String::from("app-1"),
        ..KeyVaultAccessSample::default()
    };
    learned.observe_cycle(T0, &[], &[sp.clone()], &[kv.clone()], &[]);
    let early = learned.merge_into_policy(&policy, T0 + DAY_MS);
    assert!(!early.known_ips_by_actor.contains_key("sp-1"), "actor IPs merge only after maturity");
    assert!(early.known_ips_by_actor.contains_key("seed-actor"));
    assert!(early
        .known_kv_callers
        .get("/subscriptions/sub-1/providers/microsoft.keyvault/vaults/kv1")
        .is_some_and(|s| s.contains("app-1")));
    let mature = learned.merge_into_policy(&policy, T0 + 14 * DAY_MS);
    assert!(mature.known_ips_by_actor["sp-1"].contains("198.51.100.4"));
    assert!(mature.known_ips_by_actor.contains_key("seed-actor"));

    let mut sps = vec![sp];
    let mut kvs = vec![kv];
    learned.annotate_samples(T0 + 3 * DAY_MS, &mut sps, &mut kvs, &mut []);
    assert_eq!(sps[0].baseline_sample_days, 3);
    assert_eq!(kvs[0].baseline_sample_days, Some(3));
    // Rolling window prunes stale values.
    learned.prune(T0 + 20 * DAY_MS);
    assert!(learned.actor_ips.is_empty());
}

#[test]
fn caller_attribution_join_prefers_newest_event_from_current_pull() {
    let mk = |ts: i64, caller: &str| MandatoryArmEvent {
        timestamp_ms: ts,
        caller: String::from(caller),
        caller_ip: String::from("203.0.113.1"),
        resource_id: String::from(PIP),
        operation: String::from("Microsoft.Network/publicIPAddresses/write"),
        ..MandatoryArmEvent::default()
    };
    let ring = vec![mk(T0, "old@example.invalid")];
    let current = vec![mk(T0 + 1_000, "new@example.invalid")];
    let attr = derive_caller_attributions(&current, &ring);
    assert_eq!(attr[&PIP.to_ascii_lowercase()].caller, "new@example.invalid");
    let only_ring = derive_caller_attributions(&[], &ring);
    assert_eq!(only_ring[&PIP.to_ascii_lowercase()].caller, "old@example.invalid");
}

#[tokio::test]
async fn shadow_and_active_modes_both_dispatch_full_priority() {
    let finding = MandatoryControlFinding {
        control_id: String::from("fdai.mon.al-04"),
        priority: MandatoryPriority::High,
        severity: AttackPathSeverity::Critical,
        channel: MandatoryNotificationChannel::TeamsSms,
        direct_azure_alert_sms: true,
        status: MandatoryEvaluationStatus::Violated,
        actor: String::from("a"),
        source_ip: String::new(),
        target_resource: String::from("r"),
        subscription_id: String::new(),
        event_time_ms: T0,
        title_en: String::from("t"),
        title_ko: String::from("t"),
        evidence: vec![],
        governance_proposal_hint: None,
    };
    let shadow_policy = MandatoryMonitoringPolicy::default();
    let (sev, title, is_shadow) =
        MandatoryMonitoringObserverState::dispatch_severity_and_title(&shadow_policy, &finding);
    // Shadow still pages at full priority; only the title is tagged.
    assert_eq!(sev, AlertSeverity::Critical);
    assert!(title.starts_with("[shadow] ") && is_shadow);
    let medium = MandatoryControlFinding {
        priority: MandatoryPriority::Medium,
        ..finding.clone()
    };
    let (sev, _, _) =
        MandatoryMonitoringObserverState::dispatch_severity_and_title(&shadow_policy, &medium);
    assert_eq!(sev, AlertSeverity::High);

    let mut active_policy = MandatoryMonitoringPolicy::default();
    active_policy
        .control_rollout_modes
        .insert(String::from("fdai.mon.al-04"), MandatoryRolloutMode::Active);
    let (sev, title, is_shadow) =
        MandatoryMonitoringObserverState::dispatch_severity_and_title(&active_policy, &finding);
    assert_eq!(sev, AlertSeverity::Critical);
    assert_eq!(title, "t");
    assert!(!is_shadow);

    // End to end: shadow violation dispatched and counted; identical replay suppressed.
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    state.emit_findings_to_operational_dispatcher(&[finding.clone()]).await;
    state.emit_findings_to_operational_dispatcher(&[finding]).await;
    let m = state.lane_metrics.read().await.clone();
    assert_eq!(m.shadow_findings_recorded, 1);
    assert_eq!(m.operational_alerts_emitted, 1);
    assert_eq!(m.duplicate_dispatch_suppressed, 1);
}

fn kudu_state(enabled: bool, src: Arc<MockSource>) -> MandatoryMonitoringObserverState {
    let policy = MandatoryMonitoringPolicy {
        enable_kudu_artifact_probe: enabled,
        ..MandatoryMonitoringPolicy::default()
    };
    src.set_arg(
        ARG_WEB_SITES_HOSTS_KQL,
        Ok(vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app",
            "type": "microsoft.web/sites",
            "subscriptionId": "sub-1",
            "kind": "app,linux",
            "state": "Running",
            "enabledHostNames": ["app.azurewebsites.net", "app.scm.azurewebsites.net"],
        })]),
    );
    state_with(policy, src)
}

#[tokio::test]
async fn kudu_disabled_makes_no_calls() {
    let src = Arc::new(MockSource::default());
    let state = kudu_state(false, src.clone());
    assert!(state.run_kudu_lane_with(src.as_ref(), T0).await.is_none());
    assert!(src.calls().is_empty());
    let st = state.lane_status.read().await.get(LANE_KUDU).cloned().unwrap();
    assert_eq!(st.disabled_reason.as_deref(), Some("enable_kudu_artifact_probe=false"));
}

#[test]
fn kudu_requests_are_get_bearer_only_and_allowlisted() {
    let ok = KuduGetRequest::new("https://app.scm.azurewebsites.net/", "/api/processes").unwrap();
    assert_eq!(ok.method(), "GET");
    assert_eq!(ok.auth_scheme(), "Bearer");
    assert_eq!(ok.url(), "https://app.scm.azurewebsites.net/api/processes");
    assert!(KuduGetRequest::new("https://app.scm.azurewebsites.net", "/api/command").is_err());
    assert!(KuduGetRequest::new("https://app.scm.azurewebsites.net", "/api/zipdeploy").is_err());
    assert!(KuduGetRequest::new("http://app.scm.azurewebsites.net", "/api/processes").is_err());
    assert!(KuduGetRequest::new("https://u:p@app.scm.azurewebsites.net", "/api/processes").is_err());
    assert!(validate_kudu_readonly_probe_target("https://app.scm.azurewebsites.net", "Basic").is_err());
    assert_eq!(clamp_kudu_interval_secs(None), 3_600);
    assert_eq!(clamp_kudu_interval_secs(Some("10")), 300);
    assert_eq!(clamp_kudu_interval_secs(Some("99999999")), 604_800);
}

#[tokio::test]
async fn kudu_i5_alerts_only_new_since_last_snapshot_and_unreachable_abstains() {
    let src = Arc::new(MockSource::default());
    let state = kudu_state(true, src.clone());
    src.set_kudu(
        "/api/vfs/site/wwwroot/",
        Ok(json!([
            {"name": "index.html", "mtime": "2026-06-01T00:00:00Z", "size": 10},
            {"name": "i1a2b3.py", "mtime": "2026-06-01T00:00:00Z", "size": 20}
        ])),
    );
    let r1 = state.run_kudu_lane_with(src.as_ref(), T0).await.expect("report");
    assert!(
        !r1.findings
            .iter()
            .any(|f| f.control_id == "fdai.mon.pq-03" && f.status == MandatoryEvaluationStatus::Violated),
        "first snapshot seeds the baseline"
    );
    let calls = src.calls();
    assert!(calls.iter().filter(|c| c.starts_with("kudu ")).all(|c| c.starts_with("kudu GET Bearer https://app.scm.azurewebsites.net/api/")));

    src.set_kudu(
        "/api/vfs/site/wwwroot/",
        Ok(json!([
            {"name": "index.html"}, {"name": "i1a2b3.py"}, {"name": "i9z8y7.sh"}
        ])),
    );
    let r2 = state.run_kudu_lane_with(src.as_ref(), T0 + 3_600_000).await.expect("report");
    let hit = r2
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.pq-03" && f.status == MandatoryEvaluationStatus::Violated)
        .expect("new i5 file alerts");
    assert!(hit.evidence.iter().any(|e| e.contains("i9z8y7.sh")));
    assert!(!hit.evidence.iter().any(|e| e.contains("i1a2b3")));

    // Private endpoint / RBAC denial => abstained with reason (never compliant).
    src.set_kudu("/api/vfs/site/wwwroot/", Err(String::from("kudu_unreachable: http 403")));
    let r3 = state.run_kudu_lane_with(src.as_ref(), T0 + 7_200_000).await.expect("report");
    assert_eq!(
        r3.control_statuses.get("fdai.mon.pq-03"),
        Some(&MandatoryEvaluationStatus::Abstained)
    );
    assert!(r3
        .findings
        .iter()
        .any(|f| f.evidence.iter().any(|e| e == "abstain_reason=kudu_unreachable")));
}

#[tokio::test]
async fn webhook_non_common_alert_schema_is_suppressed_without_dispatch() {
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    let payload = json!({
        "schemaId": "Microsoft.Insights/activityLogs",
        "data": {"essentials": {"alertRule": "x", "monitorCondition": "Fired"},
                 "alertContext": {"operationName": "Microsoft.Authorization/roleAssignments/write",
                                  "caller": "rogue@example.invalid"}}
    });
    let res = state.ingest_azure_alert_webhook_at(&payload, T0).await;
    assert!(!res.schema_valid);
    assert_eq!(res.dispatch_action, "suppressed_schema_invalid");
    assert!(res.findings.is_empty());
    let m = state.lane_metrics.read().await.clone();
    assert_eq!(m.operational_alerts_emitted, 0);
    assert_eq!(m.webhook_alerts_suppressed, 1);
    assert!(state.rolling_arm_events_snapshot().await.is_empty());
}

#[tokio::test]
async fn arm_ring_blob_round_trip_respects_ttl_and_hydrates() {
    let mk = |ts: i64| MandatoryArmEvent {
        timestamp_ms: ts,
        caller: String::from("c"),
        resource_id: format!("/subscriptions/sub-1/r/{ts}"),
        operation: String::from("op"),
        ..MandatoryArmEvent::default()
    };
    let now = T0 + 70 * 60_000;
    let events = vec![mk(T0), mk(now - 30 * 60_000), mk(now - 60_000)];
    let blob = encode_arm_ring_blob(&events, 2_048);
    let sql = super::persistence::build_upsert_state_blob_sql(
        super::persistence::ARM_RING_BLOB_KEY,
        &blob,
        now,
        Some(now + 65 * 60_000),
    )
    .unwrap();
    assert!(sql.contains("mandatory_monitoring_state_blobs") && sql.contains("ON CONFLICT"));
    let decoded = decode_arm_ring_blob(&blob, now, 65 * 60_000);
    assert_eq!(decoded.len(), 2, "events older than 65m dropped");
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    assert_eq!(state.merge_hydrated_ring(decoded.clone()).await, 2);
    assert_eq!(state.merge_hydrated_ring(decoded).await, 2, "hydrate is idempotent");
    assert!(super::persistence::build_upsert_state_blob_sql("bad\u{0}key", &blob, now, None).is_err());
}

#[test]
fn arg_rows_map_to_snapshot_with_nsg_open_rules_and_sql_fallback() {
    let rows = ArgFastLaneRows {
        sites: vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/restore-1",
            "type": "microsoft.web/sites/slots", "subscriptionId": "sub-1", "state": "Stopped"
        })],
        nsg_and_fw: vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg1",
            "type": "microsoft.network/networksecuritygroups", "subscriptionId": "sub-1",
            "properties": {"securityRules": [
                {"name": "open", "properties": {"access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "*"}},
                {"name": "out", "properties": {"access": "Allow", "direction": "Outbound", "sourceAddressPrefix": "*"}},
                {"name": "vnet", "properties": {"access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "VirtualNetwork"}}
            ]}
        })],
        sql_fw_fallback: super::collectors::arm_firewall_rules_to_rows(
            "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Sql/servers/sql1",
            &json!({"value": [{"id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Sql/servers/sql1/firewallRules/all",
                    "properties": {"startIpAddress": "0.0.0.0", "endIpAddress": "255.255.255.255"}}]}),
        ),
        ..ArgFastLaneRows::default()
    };
    let snaps = build_arg_security_snapshots(&[String::from("SUB-1")], &rows);
    let snap = &snaps["sub-1"];
    assert_eq!(snap.slots.values().next().map(String::as_str), Some("restore-1"));
    assert_eq!(snap.stopped_app_ids.len(), 1);
    assert_eq!(snap.nsg_internet_allow_rules.len(), 1);
    assert_eq!(snap.sql_open_firewall_rules.len(), 1);
    assert!(super::collectors::arg_missing_sql_firewall_rules(&rows.nsg_and_fw));
    assert_eq!(format_iso_utc(T0), "2026-06-01T00:00:00Z");
}

#[tokio::test]
async fn mock_weekly_lane_keeps_only_run_from_package_flag_and_basic_auth_state() {
    let src = Arc::new(MockSource::default());
    src.set_arg(
        super::arg_and_kudu::ARG_WEB_SITES_AND_SLOTS_KQL,
        Ok(vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app",
            "subscriptionId": "sub-1"
        })]),
    );
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let r = state.run_weekly_lane_with(src.as_ref(), T0).await.expect("report");
    assert_ne!(
        r.control_statuses.get("fdai.mon.pq-03"),
        Some(&MandatoryEvaluationStatus::Unobserved)
    );
    assert!(r.weekly_drift_noncompliant_apps.is_empty());
    let calls = src.calls();
    assert!(calls.iter().any(|c| c == "arm_list"));
    assert!(calls
        .iter()
        .any(|c| c.contains("/basicPublishingCredentialsPolicies/scm?api-version=")));
    let rendered = fdai_http_runtime::serde_json::to_string(&r).unwrap();
    assert!(!rendered.contains("SECRET"), "app-setting values never retained");
}

#[tokio::test]
async fn mock_baseline_lane_abstains_without_14_day_history() {
    let src = Arc::new(MockSource::default());
    src.set_la(
        super::collectors::LA_SP_SIGNIN_15M_KQL,
        Ok(vec![json!({
            "TimeGenerated": format_iso_utc(T0),
            "ServicePrincipalId": "sp-1",
            "IPAddress": "198.51.100.9",
            "ResourceDisplayName": "Azure Resource Manager",
            "IsMi": false
        })]),
    );
    src.set_la(
        super::collectors::LA_KEYVAULT_15M_KQL,
        Ok(vec![json!({
            "LastTime": format_iso_utc(T0),
            "ResourceId": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv1",
            "SubscriptionId": "sub-1", "Caller": "app-1", "CallerIp": "10.0.0.4",
            "Reads": 2, "OperationName": "SecretGet"
        })]),
    );
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
    for cid in ["fdai.mon.ex-08", "fdai.mon.ex-09"] {
        assert_ne!(
            r.control_statuses.get(cid),
            Some(&MandatoryEvaluationStatus::Compliant),
            "{cid} must not be compliant during warm-up"
        );
    }
    // Learned after evaluation.
    assert!(state.learned.read().await.kv_callers.len() == 1);
}

#[test]
fn flex_consumption_apps_use_function_execution_metrics() {
    use super::collectors::{app_metric_names, app_requests_from_metrics, build_app_inventory};
    let rows = vec![
        json!({"id": "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/sites/flex",
            "type": "microsoft.web/sites", "kind": "functionapp,linux", "sku": "FlexConsumption",
            "subscriptionId": "s", "state": "Running", "enabledHostNames": []}),
        json!({"id": "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/sites/web",
            "type": "microsoft.web/sites", "kind": "app", "sku": "Standard",
            "subscriptionId": "s", "state": "Running", "enabledHostNames": []}),
    ];
    let inv = build_app_inventory(&rows);
    let flex = inv.iter().find(|a| a.resource_id.ends_with("/flex")).unwrap();
    let web = inv.iter().find(|a| a.resource_id.ends_with("/web")).unwrap();
    assert!(flex.is_flex_consumption && !web.is_flex_consumption);
    assert_eq!(app_metric_names(flex), ("OnDemandFunctionExecutionCount,AlwaysReadyFunctionExecutionCount", None));
    assert_eq!(app_metric_names(web), ("Requests,BytesSent", Some("CpuTime,AppConnections")));
    let mut m = std::collections::BTreeMap::new();
    m.insert(String::from("OnDemandFunctionExecutionCount"), 7.0);
    m.insert(String::from("AlwaysReadyFunctionExecutionCount"), 3.0);
    m.insert(String::from("Requests"), 99.0);
    assert_eq!(app_requests_from_metrics(flex, &m), 10);
    assert_eq!(app_requests_from_metrics(web, &m), 99);
}
