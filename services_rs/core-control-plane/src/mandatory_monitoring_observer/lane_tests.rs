// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use super::lanes::{decode_arm_ring_blob, encode_arm_ring_blob, LANE_BASELINE, LANE_FAST, LANE_KUDU, LANE_WEEKLY};
use super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource, SourceFuture};
use super::*;
use fdai_contracts::subscription_security::AttackPathSeverity;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryNotificationChannel;

/// 2026-06-01T00:00:00Z (= 09:00 KST, Monday).
const T0: i64 = 1_780_272_000_000;

#[derive(Default)]
struct MockSource {
    arg: Mutex<BTreeMap<String, Result<Vec<Value>, String>>>,
    la: Mutex<BTreeMap<String, Result<Vec<Value>, String>>>,
    kudu: Mutex<BTreeMap<String, Result<Value, String>>>,
    calls: Mutex<Vec<String>>,
    /// Per-workspace LA failure injection (`workspace -> error`).
    la_ws_fail: Mutex<BTreeMap<String, String>>,
    /// ARM GET responses keyed by path prefix (default `{"value": []}`).
    arm: Mutex<BTreeMap<String, Result<Value, String>>>,
    /// Flow logs that only a storage account has.
    flow_files: super::flow_log_blobs::tests::Storage,
    /// Answers of the price list, the next one last.
    prices: Mutex<Vec<Result<Value, String>>>,
}

impl MockSource {
    fn fail_workspace(&self, ws: &str, err: &str) {
        self.la_ws_fail.lock().unwrap().insert(ws.to_string(), err.to_string());
    }
    fn set_arm(&self, path_prefix: &str, v: Result<Value, String>) {
        self.arm.lock().unwrap().insert(path_prefix.to_string(), v);
    }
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
    fn storage_get<'a>(&'a self, account: &'a str, path: &'a str, range: Option<(u64, u64)>) -> SourceFuture<'a, Vec<u8>> {
        self.flow_files.storage_get(account, path, range)
    }
    fn list_prices<'a>(&'a self, _filter: &'a str) -> SourceFuture<'a, Value> {
        let next = self.prices.lock().unwrap().pop();
        Box::pin(async move { next.unwrap_or_else(|| Err(String::from("prices_timeout"))) })
    }
    fn microsoft_addresses<'a>(&'a self, s: &'a str, l: &'a str) -> SourceFuture<'a, super::flow_log_blobs::AddressRanges> {
        self.flow_files.microsoft_addresses(s, l)
    }
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], kql: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.calls.lock().unwrap().push(String::from("arg"));
        let r = self.arg.lock().unwrap().get(kql).cloned().unwrap_or(Ok(Vec::new()));
        Box::pin(async move { r })
    }
    fn query_log_analytics<'a>(&'a self, w: &'a str, kql: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        self.calls.lock().unwrap().push(String::from("la"));
        let r = match self.la_ws_fail.lock().unwrap().get(w).cloned() {
            Some(e) => Err(e),
            None => {
                let set = self.la.lock().unwrap();
                let hit = set.iter().find(|(k, _)| super::source_windows::same_query(k, kql));
                hit.map_or_else(|| Ok(Vec::new()), |(_, rows)| rows.clone())
            }
        };
        Box::pin(async move { r })
    }
    fn arm_get<'a>(&'a self, p: &'a str) -> SourceFuture<'a, Value> {
        self.calls.lock().unwrap().push(format!("arm_get {p}"));
        let r = self
            .arm
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| p.starts_with(k.as_str()))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| Ok(json!({"value": []})));
        Box::pin(async move { r })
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
            workspace_ids: vec![String::from("ws-1")],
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
    assert_eq!(r1.total_controls_registered, MANDATORY_CONTROL_COUNT);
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

/// Azure lists the rules of a database only on the server, and one that does not answer must not stop
/// the comparison of everything else.
#[tokio::test]
async fn a_database_that_opens_is_found_and_a_silent_one_hides_nothing() {
    const CACHE: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Cache/Redis/cache";
    const SQL: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Sql/servers/db";
    let src = Arc::new(MockSource::default());
    src.set_arg(super::database_firewalls::ARG_DATABASE_SERVERS_KQL, Ok(vec![
        json!({"id": CACHE, "type": "microsoft.cache/redis"}), json!({"id": SQL, "type": "microsoft.sql/servers"}),
    ]));
    src.set_arm(SQL, Err(String::from("http 403: AuthorizationFailed")));
    let answer = |start: &str, end: &str| Ok(json!({"value": [{"id": format!("{CACHE}/firewallRules/a"), "properties": {"startIP": start, "endIP": end}}]}));
    src.set_arm(CACHE, answer("203.0.113.4", "203.0.113.4"));
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let found = |r: &MandatoryMonitoringReport| r.findings.iter().filter(|f| f.control_id == "fdai.mon.pq-02" && f.status == MandatoryEvaluationStatus::Violated).map(|f| f.target_resource.clone()).collect::<Vec<_>>();
    let r1 = state.run_fast_lane_with(src.as_ref(), T0).await.expect("report");
    assert!(found(&r1).is_empty());
    src.set_arm(CACHE, answer("0.0.0.0", "255.255.255.255"));
    let r2 = state.run_fast_lane_with(src.as_ref(), T0 + 300_000).await.expect("report");
    assert_eq!(found(&r2), [format!("{CACHE}/firewallRules/a")]);
    let status = state.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
    assert!(status.source_errors.contains_key("arm_database_firewalls"));
}

#[tokio::test]
async fn source_failure_is_isolated_and_never_reported_compliant() {
    let src = Arc::new(MockSource::default());
    src.set_arg(super::arg_and_kudu::ARG_PUBLIC_IPS_KQL, Err(String::from("ARG HTTP 503")));
    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0))]));
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    let r = state.run_fast_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
    // Incomplete ARG generation => no snapshot => pq-02 abstains and names the source.
    assert_eq!(
        r.control_statuses.get("fdai.mon.pq-02"),
        Some(&MandatoryEvaluationStatus::Abstained)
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

#[tokio::test]
async fn a_service_that_just_started_is_checking_until_every_check_ran_once() {
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    assert!(!state.first_check_running(T0).await, "nothing was started");
    state.checks_started_ms.store(T0, std::sync::atomic::Ordering::Relaxed);
    assert!(state.first_check_running(T0 + 60_000).await);
    assert!(!state.first_check_running(T0 + 36 * 60_000).await, "a check that hangs is no first check");
    for lane in [LANE_FAST, LANE_BASELINE, LANE_WEEKLY] {
        state.run_lane_once(lane).await;
    }
    assert!(state.first_check_running(T0 + 60_000).await, "one check has not run yet");
    state.run_lane_once(LANE_KUDU).await;
    assert!(!state.first_check_running(T0 + 60_000).await);

    state.lane_status.write().await.clear();
    state.checks_started_ms.store(current_unix_ms(), std::sync::atomic::Ordering::Relaxed);
    let report = state.build_readiness_report().await;
    assert!(report.first_check_running);
    assert_eq!(report.overall_status, "first_check_running");
    assert!(!report.advisories.iter().any(|a| a.code == "collector_feed_unobserved"));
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

/// Addresses may have been learned for weeks when the first caller becomes known.
#[test]
fn a_caller_of_an_ai_service_is_new_only_after_callers_were_learned_for_days() {
    let policy = MandatoryMonitoringPolicy::default();
    let mut learned = LearnedIdentityBaselines::default();
    let account = "/subscriptions/sub-1/providers/microsoft.cognitiveservices/accounts/ai1";
    let call = AoaiUsageWindowSample { timestamp_ms: T0, resource_id: String::from(account), caller_identity: String::from("app-1"), ..AoaiUsageWindowSample::default() };
    learned.observe_cycle(T0, &[], &[], &[], &[call]);
    assert!(!learned.merge_into_policy(&policy, T0 + DAY_MS).known_aoai_callers.contains_key(account));
    assert!(learned.merge_into_policy(&policy, T0 + 14 * DAY_MS).known_aoai_callers[account].contains("app-1"));
    let mut seeded = policy;
    seeded.known_aoai_callers.insert(String::from(account), [String::from("app-0")].into_iter().collect());
    assert_eq!(learned.merge_into_policy(&seeded, T0 + DAY_MS).known_aoai_callers[account].len(), 2);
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
    state.enqueue_findings(&[finding.clone()]).await;
    state.enqueue_findings(&[finding]).await;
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
async fn arm_ring_blob_round_trip_survives_a_long_stop() {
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
    let decoded = decode_arm_ring_blob(&blob);
    assert_eq!(decoded.len(), 3, "a stop of any length keeps the events before it");
    let state = MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()));
    assert_eq!(state.merge_hydrated_ring(decoded.clone()).await, 3);
    assert_eq!(state.merge_hydrated_ring(decoded).await, 3, "hydrate is idempotent");
    assert!(super::persistence::build_upsert_state_blob_sql("bad\u{0}key", &blob, now, None).is_err());
}

#[test]
fn arg_rows_map_to_snapshot_with_nsg_open_rules() {
    let rows = ArgFastLaneRows {
        sites: vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/restore-1",
            "type": "microsoft.web/sites/slots", "subscriptionId": "sub-1", "state": "Stopped"
        })],
        nsg: vec![json!({
            "id": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg1",
            "type": "microsoft.network/networksecuritygroups", "subscriptionId": "sub-1",
            "properties": {"securityRules": [
                {"name": "open", "properties": {"access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "*"}},
                {"name": "out", "properties": {"access": "Allow", "direction": "Outbound", "sourceAddressPrefix": "*"}},
                {"name": "vnet", "properties": {"access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "VirtualNetwork"}}
            ]}
        })],
        ..ArgFastLaneRows::default()
    };
    let snaps = build_arg_security_snapshots(&[String::from("SUB-1")], &rows);
    let snap = &snaps["sub-1"];
    assert_eq!(snap.slots.values().next().map(String::as_str), Some("restore-1"));
    assert_eq!(snap.stopped_app_ids.len(), 1);
    assert_eq!(snap.nsg_internet_allow_rules.len(), 1);
    let mut shut = rows.clone();
    shut.nsg[0]["properties"]["securityRules"][0]["properties"]["destinationPortRange"] = json!("22");
    shut.nsg[0]["properties"]["securityRules"][0]["properties"]["priority"] = json!(300);
    let deny = json!({"name": "no", "properties": {"access": "Deny", "direction": "Inbound", "priority": 200, "protocol": "*",
        "sourceAddressPrefix": "*", "destinationAddressPrefix": "*", "destinationPortRange": "*"}});
    shut.nsg[0]["properties"]["securityRules"].as_array_mut().unwrap().push(deny);
    assert!(build_arg_security_snapshots(&[String::from("sub-1")], &shut)["sub-1"].nsg_internet_allow_rules.is_empty());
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

/// A Linux web app has no `AppConnections` metric, and Azure answers no other metric of that request.
#[tokio::test]
async fn a_metric_the_app_does_not_have_does_not_hide_the_others() {
    const APP: &str = "/subscriptions/s/resourceGroups/r/providers/Microsoft.Web/sites/web";
    let refused = |name: &str| -> Result<Value, String> {
        Err(format!("http 400: {{\"code\":\"BadRequest\",\"message\":\"Failed to find metric configuration for provider: \
            Microsoft.Web, resource Type: sites, metric: {name}, Valid metrics: Requests,B\"}}"))
    };
    let names = "CpuTime,AppConnections";
    let left = |e: &str| super::collectors::metric_names_without_refused(names, e);
    assert_eq!(left(&refused("AppConnections").unwrap_err() as &str).as_deref(), Some("CpuTime"));
    assert_eq!(left(&refused("CpuTime").unwrap_err() as &str).as_deref(), Some("AppConnections"));
    assert_eq!(left(&refused("Other").unwrap_err() as &str), None);
    assert_eq!(left("http 403: AuthorizationFailed"), None);
    assert_eq!(super::collectors::metric_names_without_refused("CpuTime", &refused("CpuTime").unwrap_err()), None);

    let src = Arc::new(MockSource::default());
    let path = |names: &str| {
        format!("{APP}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={names}&")
    };
    src.set_arm(&path(names), refused("AppConnections"));
    src.set_arg(super::collectors::ARG_WEB_SITES_HOSTS_KQL, Ok(vec![json!({"id": APP,
        "type": "microsoft.web/sites", "kind": "app,linux", "subscriptionId": "s", "state": "Running"})]));
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    state.run_baseline_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
    let asked = src.calls().iter().filter(|c| c.contains(&path("CpuTime"))).count();
    assert_eq!(asked, 1);
    assert_eq!(state.lane_status.read().await["baseline_anomaly"].source_errors.get("metrics_app_service"), None);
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

// ---------------------------------------------------------------------------------------------
// Multi-workspace read-in-place (50+ subscriptions over several existing LA workspaces)
// ---------------------------------------------------------------------------------------------

#[path = "outage_tests.rs"]
mod outage;

#[path = "egress_lane_tests.rs"]
mod egress;

mod multi_workspace {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
        ActivityLogCoverageState, MandatoryEvaluationStatus, MandatoryMonitoringPolicy,
        ABSTAIN_LA_RESULT_TRUNCATED, ACTIVITY_LOG_COVERAGE_ACTOR, ACTIVITY_LOG_COVERAGE_GAP_ADVISORY,
        MANDATORY_ACTIVITY_LOG_OPERATIONS, MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES,
    };
    use fdai_http_runtime::serde_json::{json, Value};

    use super::super::collectors::{
        classify_activity_log_coverage, clamp_la_group_size, dedupe_activity_rows,
        diagnostic_settings_la_workspaces, format_iso_utc, la_query_row_cap,
        resolve_workspace_ids, subscription_diagnostic_settings_path, workspace_customer_id_map,
        ARG_LOG_ANALYTICS_WORKSPACES_KQL, LA_AZURE_ACTIVITY_10M_KQL, MAX_MANDATORY_WORKSPACES,
    };
    use super::super::activity_log_coverage::coverage_gap_digest;
    use super::super::lanes::LANE_FAST;
    use super::super::telemetry_source::{
        build_la_multi_query_body, chunk_workspaces, classify_la_error_response,
        run_multi_workspace_query, LaGroupError,
    };
    use super::super::*;
    use super::{activity_row, cfg, MockSource, T0};

    const SUB_A: &str = "00000000-0000-0000-0000-00000000000a";
    const SUB_B: &str = "00000000-0000-0000-0000-00000000000b";
    const LAW_1: &str = "/subscriptions/00000000-0000-0000-0000-0000000000f1/resourceGroups/rg/providers/Microsoft.OperationalInsights/workspaces/law-1";
    const LAW_2: &str = "/subscriptions/00000000-0000-0000-0000-0000000000f2/resourceGroups/rg/providers/Microsoft.OperationalInsights/workspaces/law-2";

    fn ws(n: usize) -> String {
        format!("00000000-0000-0000-0000-{n:012}")
    }

    fn state(workspaces: &[&str], subs: &[&str], src: Arc<MockSource>) -> MandatoryMonitoringObserverState {
        MandatoryMonitoringObserverState::new(cfg(MandatoryMonitoringPolicy::default()))
            .with_collection_config(MandatoryCollectionConfig {
                subscriptions: subs.iter().map(|s| (*s).to_string()).collect(),
                workspace_ids: workspaces.iter().map(|s| (*s).to_string()).collect(),
                ..MandatoryCollectionConfig::default()
            })
            .with_telemetry_source(src)
    }

    #[test]
    fn workspace_resolution_unions_all_keys_dedupes_validates_and_caps() {
        let env: BTreeMap<&str, String> = BTreeMap::from([
            ("FDAI_MANDATORY_WORKSPACE_IDS", format!("{}, {};bad/id {}", ws(1), ws(2), ws(1).to_uppercase())),
            ("FDAI_MANDATORY_WORKSPACE_ID", ws(3)),
            ("FDAI_MONITOR_WORKSPACE_ID", ws(2)),
            ("FDAI_MONITOR_WORKSPACE_IDS", format!("{} {}", ws(4), ws(5))),
        ]);
        let got = resolve_workspace_ids(|k| env.get(k).cloned());
        assert_eq!(got, vec![ws(1), ws(2), ws(3), ws(4), ws(5)]);

        let many: String = (0..100).map(ws).collect::<Vec<_>>().join(",");
        let capped = resolve_workspace_ids(|k| (k == "FDAI_MONITOR_WORKSPACE_IDS").then(|| many.clone()));
        assert_eq!(capped.len(), MAX_MANDATORY_WORKSPACES);
        assert!(resolve_workspace_ids(|_| None).is_empty());

        assert_eq!(clamp_la_group_size(None), 10);
        assert_eq!(clamp_la_group_size(Some("0")), 1);
        assert_eq!(clamp_la_group_size(Some("500")), 50);
        assert_eq!(clamp_la_group_size(Some("x")), 10);
    }

    #[test]
    fn groups_chunk_deduped_workspaces_and_body_lists_secondaries_only() {
        let mut list: Vec<String> = (0..23).map(ws).collect();
        list.push(ws(3).to_uppercase());
        let groups = chunk_workspaces(&list, 10);
        assert_eq!(groups.iter().map(Vec::len).collect::<Vec<_>>(), vec![10, 10, 3]);
        assert_eq!(chunk_workspaces(&list, 0).len(), 23, "clamped to >= 1");

        let body = build_la_multi_query_body(&groups[2], "AzureActivity | take 1", "PT15M");
        assert_eq!(body["workspaces"], json!([ws(21), ws(22)]));
        let single = build_la_multi_query_body(&[ws(1)], "q", "PT1H");
        assert!(single.get("workspaces").is_none());
    }

    #[test]
    fn la_errors_are_classified_and_sanitized() {
        let body = json!({"error": {"code": "BadArgumentError", "message": "secret-ish detail",
            "details": [{"code": "FailedToResolveResource", "message": format!("Identity '{}' could not be resolved", ws(7)),
                "target": "workspaces", "value": ws(7)}]}});
        assert_eq!(classify_la_error_response(400, &body), LaGroupError::Unresolvable(vec![ws(7)]));
        let msg_only = json!({"error": {"code": "BadArgumentError", "details": [
            {"code": "FailedToResolveResource", "message": format!("Identity '{}' could not be resolved", ws(8))}]}});
        assert_eq!(classify_la_error_response(400, &msg_only), LaGroupError::Unresolvable(vec![ws(8)]));
        let forbidden = json!({"error": {"code": "InsufficientAccessError", "message": "token eyJ.abc.def"}});
        let LaGroupError::Other(reason) = classify_la_error_response(403, &forbidden) else {
            panic!("403 is not unresolvable");
        };
        assert_eq!(reason, "http_403:InsufficientAccessError");
        assert!(!reason.contains("eyJ"));
        assert_eq!(classify_la_error_response(500, &Value::Null), LaGroupError::Other(String::from("http_500")));
    }

    #[tokio::test]
    async fn unresolvable_workspace_is_dropped_and_remainder_retried_once() {
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
        let bad = ws(2);
        let list = vec![ws(1), ws(2), ws(3)];
        let c = calls.clone();
        let out = run_multi_workspace_query(&list, 10, 4, move |g: Vec<String>| {
            let c = c.clone();
            let bad = bad.clone();
            async move {
                c.lock().unwrap().push(g.clone());
                if g.contains(&bad) {
                    Err(LaGroupError::Unresolvable(vec![bad]))
                } else {
                    Ok(g.iter().map(|w| json!({"TenantId": w})).collect())
                }
            }
        })
        .await;
        assert_eq!(out.failed_workspaces, BTreeMap::from([(ws(2), String::from("unresolvable"))]));
        assert_eq!(out.ok_workspaces, vec![ws(1), ws(3)]);
        assert_eq!(out.rows.len(), 2);
        assert_eq!(out.requests, 2, "one group request + one retry of the remainder");
        assert_eq!(calls.lock().unwrap()[1], vec![ws(1), ws(3)]);
    }

    #[tokio::test]
    async fn other_group_failure_falls_back_per_workspace_with_bounded_concurrency() {
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let list: Vec<String> = (1..=12).map(ws).collect();
        let forbidden = ws(5);
        let (f, p) = (in_flight.clone(), peak.clone());
        let out = run_multi_workspace_query(&list, 3, 2, move |g: Vec<String>| {
            let (f, p, forbidden) = (f.clone(), p.clone(), forbidden.clone());
            async move {
                let now = f.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(now, Ordering::SeqCst);
                tokio::task::yield_now().await;
                f.fetch_sub(1, Ordering::SeqCst);
                if g.contains(&forbidden) {
                    Err(LaGroupError::Other(String::from("http_403:InsufficientAccessError")))
                } else {
                    Ok(vec![json!({"n": g.len()})])
                }
            }
        })
        .await;
        assert_eq!(out.failed_workspaces.len(), 1);
        assert_eq!(out.failed_workspaces.get(&ws(5)).map(String::as_str), Some("http_403:InsufficientAccessError"));
        assert_eq!(out.ok_workspaces.len(), 11, "the other members of the failing group survive");
        // 4 groups + 3 per-workspace fallbacks for the failing group.
        assert_eq!(out.requests, 7);
        assert!(peak.load(Ordering::SeqCst) <= 2, "group concurrency is bounded");
    }

    #[test]
    fn activity_rows_dedupe_by_event_data_id_then_ring_key() {
        let mut a = activity_row(&format_iso_utc(T0));
        a["EventDataId"] = json!("evt-1");
        a["TenantId"] = json!(ws(1));
        let mut b = a.clone();
        b["TenantId"] = json!(ws(2));
        let no_id_1 = activity_row(&format_iso_utc(T0 + 1_000));
        let no_id_2 = no_id_1.clone();
        let (rows, dropped) = dedupe_activity_rows(vec![a, b, no_id_1, no_id_2]);
        assert_eq!((rows.len(), dropped), (2, 2));
    }

    #[test]
    fn activity_kql_prefilters_exactly_the_rule_operations_and_projects_dedupe_columns() {
        for op in MANDATORY_ACTIVITY_LOG_OPERATIONS {
            assert!(LA_AZURE_ACTIVITY_10M_KQL.contains(&format!("'{op}'")), "KQL pre-filter misses {op}");
        }
        for suffix in MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES {
            assert!(LA_AZURE_ACTIVITY_10M_KQL.contains(&format!("endswith '{suffix}'")), "KQL misses {suffix}");
        }
        let in_list = LA_AZURE_ACTIVITY_10M_KQL.matches("', '").count() + 1;
        assert!(in_list >= MANDATORY_ACTIVITY_LOG_OPERATIONS.len());
        assert!(LA_AZURE_ACTIVITY_10M_KQL.contains("EventDataId, TenantId"));
        assert_eq!(la_query_row_cap(LA_AZURE_ACTIVITY_10M_KQL), 5_000);
        assert_eq!(la_query_row_cap("T | take 100"), 100);
        assert_eq!(la_query_row_cap("T | summarize count()"), 5_000);
    }

    #[test]
    fn request_columns_match_the_kql_projection_and_reach_the_engine() {
        use super::super::collectors::{map_activity_rows_to_arm_events, ACTIVITY_REQUEST_COLUMNS};
        for (column, pointer) in ACTIVITY_REQUEST_COLUMNS {
            let path = format!("tostring(Req{})", pointer.replace('/', "."));
            assert!(LA_AZURE_ACTIVITY_10M_KQL.contains(&path), "KQL misses {path}");
            assert!(LA_AZURE_ACTIVITY_10M_KQL.contains(&format!(" {column} = ")), "KQL misses {column}");
        }
        assert_eq!(
            LA_AZURE_ACTIVITY_10M_KQL.matches("tostring(Req.").count(),
            ACTIVITY_REQUEST_COLUMNS.len(),
            "every projected body value is in the shared list"
        );

        let row = |op: &str, extra: Value| {
            let mut r = activity_row(&format_iso_utc(T0));
            r["OperationNameValue"] = json!(op);
            for (k, v) in extra.as_object().expect("object") {
                r[k] = v.clone();
            }
            map_activity_rows_to_arm_events(&[r], T0).remove(0).request_scalars
        };
        let vmss = "MICROSOFT.COMPUTE/VIRTUALMACHINESCALESETS/WRITE";
        assert_eq!(row(vmss, json!({"DeploymentSku": "Standard_NC6s_v3"}))["vm_size"], "Standard_NC6s_v3");
        let storage = row(
            "microsoft.storage/storageaccounts/write",
            json!({"DeploymentSku": "Standard_LRS", "AllowBlobPublicAccess": "true", "WafMode": ""}),
        );
        assert_eq!(storage.len(), 1, "blank and unrelated columns stay absent: {storage:?}");
        assert_eq!(storage["allow_blob_public_access"], "true");
    }

    #[tokio::test]
    async fn mass_deletion_is_found_across_batches_and_unproven_writes_stay_abstained() {
        use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent;
        let ev = |op: &str, i: usize, ts: i64| MandatoryArmEvent {
            timestamp_ms: ts,
            subscription_id: SUB_A.to_string(),
            caller: String::from("rogue@example.invalid"),
            operation: op.to_string(),
            resource_id: format!("/subscriptions/{SUB_A}/resourceGroups/rg/providers/p/t/r-{i}"),
            status: String::from("Success"),
            ..MandatoryArmEvent::default()
        };
        let del = "Microsoft.Compute/disks/delete";
        let st = state(&["ws-1"], &[], Arc::new(MockSource::default()));
        let cycle = |arm_events: Vec<MandatoryArmEvent>, now_ms: i64| {
            let st = st.clone();
            async move {
                st.evaluate_cycle(MandatoryEvaluationRequest {
                    now_ms: Some(now_ms),
                    arm_events,
                    ..MandatoryEvaluationRequest::default()
                })
                .await
            }
        };
        let status = |r: &MandatoryMonitoringReport, cid: &str| r.control_statuses[cid];

        // 15 deletions, an unproven GPU-capable VM write, then 5 more deletions, one of them late.
        let mut first: Vec<_> = (0..15).map(|i| ev(del, i, T0 + 60_000 + i as i64)).collect();
        first.push(ev("Microsoft.Compute/virtualMachines/write", 90, T0 + 60_000));
        let r = cycle(first, T0 + 120_000).await;
        assert_eq!(status(&r, "fdai.mon.ex-12"), MandatoryEvaluationStatus::Compliant);
        assert_eq!(status(&r, "fdai.mon.al-31"), MandatoryEvaluationStatus::Abstained);

        let second = (15..20).map(|i| ev(del, i, T0 + 50_000 + i as i64)).collect();
        let r = cycle(second, T0 + 180_000).await;
        assert_eq!(status(&r, "fdai.mon.ex-12"), MandatoryEvaluationStatus::Violated);
        assert_eq!(r.findings.iter().filter(|f| f.control_id == "fdai.mon.ex-12").count(), 1);
        assert_eq!(status(&r, "fdai.mon.al-31"), MandatoryEvaluationStatus::Abstained);

        // A later unrelated batch by someone else does not re-report the old burst.
        let mut other = ev("Microsoft.Resources/tags/write", 99, T0 + 200_000);
        other.caller = String::from("ops@example.invalid");
        let r = cycle(vec![other], T0 + 240_000).await;
        assert_eq!(status(&r, "fdai.mon.ex-12"), MandatoryEvaluationStatus::Compliant);
    }

    #[tokio::test]
    async fn truncated_activity_result_abstains_instead_of_compliant() {
        let src = Arc::new(MockSource::default());
        let benign = json!({"TimeGenerated": format_iso_utc(T0), "SubscriptionId": SUB_A,
            "Caller": "ops@example.invalid", "OperationNameValue": "MICROSOFT.RESOURCES/TAGS/WRITE",
            "ResourceId": "/subscriptions/x/resourceGroups/rg", "ActivityStatusValue": "Success"});
        src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![benign; 5_000]));
        let st = state(&["ws-1"], &[], src.clone());
        let r = st.run_fast_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
        assert!(st.lane_metrics.read().await.la_result_truncated >= 1);
        for cid in ["fdai.mon.al-01", "fdai.mon.al-21", "fdai.mon.ex-03", "fdai.mon.al-22", "fdai.mon.ex-12"] {
            assert_eq!(r.control_statuses.get(cid), Some(&MandatoryEvaluationStatus::Abstained), "{cid}");
        }
        let f = r.findings.iter().find(|f| f.evidence.iter().any(|e| e == &format!("abstain_reason={ABSTAIN_LA_RESULT_TRUNCATED}")));
        assert!(f.is_some(), "one truncation abstention finding");
        assert!(st.lane_metrics.read().await.duplicate_activity_rows_dropped >= 4_999);

        // Below the cap => no abstention.
        let src2 = Arc::new(MockSource::default());
        src2.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0))]));
        let st2 = state(&["ws-1"], &[], src2.clone());
        let r2 = st2.run_fast_lane_with(src2.as_ref(), T0 + 60_000).await.expect("report");
        assert_ne!(r2.control_statuses.get("fdai.mon.al-01"), Some(&MandatoryEvaluationStatus::Abstained));
    }

    #[tokio::test]
    async fn one_failing_workspace_never_hides_the_others() {
        let src = Arc::new(MockSource::default());
        src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0))]));
        src.fail_workspace("ws-2", "http 403");
        let st = state(&["ws-1", "ws-2", "WS-1"], &[], src.clone());
        let r = st.run_fast_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
        assert_ne!(r.control_statuses.get("fdai.mon.al-10"), Some(&MandatoryEvaluationStatus::Unobserved));
        let failures = st.workspace_query_failures().await;
        assert!(failures.get("ws-2").is_some_and(|r| r.starts_with("la_") && r.ends_with(": http_403")));
        assert!(!failures.contains_key("ws-1"));
        let lane = st.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
        assert!(lane.sources_ok.iter().any(|s| s == "la_azure_activity_10m"));
        assert!(lane.source_errors.contains_key("la_azure_activity_10m_workspaces"));

        // Every workspace failing => source error, inputs empty (never compliant).
        src.fail_workspace("ws-1", "http 403");
        let r2 = st.run_fast_lane_with(src.as_ref(), T0 + 120_000).await;
        let lane2 = st.lane_status.read().await.get(LANE_FAST).cloned().unwrap();
        assert!(lane2.source_errors.get("la_azure_activity_10m").is_some_and(|e| e.starts_with("all_workspaces_failed")));
        if let Some(r2) = r2 {
            assert_ne!(r2.control_statuses.get("fdai.mon.al-10"), Some(&MandatoryEvaluationStatus::Compliant));
        }
    }

    #[test]
    fn coverage_classification_covered_unreadable_unrouted() {
        let map = workspace_customer_id_map(&[
            json!({"id": LAW_1, "customerId": "WS-1"}),
            json!({"id": LAW_2, "customerId": "ws-2"}),
        ]);
        let configured: BTreeSet<String> = ["ws-1", "ws-3"].iter().map(|s| (*s).to_string()).collect();
        let readable: BTreeSet<String> = ["ws-1"].iter().map(|s| (*s).to_string()).collect();
        let to = |id: &str| json!({"value": [{"properties": {"workspaceId": id, "logs": [{"category": "Administrative", "enabled": true}]}}]});
        let classify = |v: Result<&Value, &str>| classify_activity_log_coverage(SUB_A, v, &map, &configured, &readable);

        let c = classify(Ok(&to(LAW_1)));
        assert_eq!(c.state, ActivityLogCoverageState::Covered);
        let not_cfg = classify(Ok(&to(LAW_2)));
        assert_eq!((not_cfg.state, not_cfg.detail.as_str()), (ActivityLogCoverageState::Unreadable, "workspace_not_configured"));
        let invisible = classify(Ok(&to("/subscriptions/x/resourceGroups/r/providers/Microsoft.OperationalInsights/workspaces/hidden")));
        assert_eq!((invisible.state, invisible.detail.as_str()), (ActivityLogCoverageState::Unreadable, "workspace_not_visible"));
        let map3 = workspace_customer_id_map(&[json!({"id": LAW_2, "customerId": "ws-3"})]);
        let failed = classify_activity_log_coverage(SUB_A, Ok(&to(LAW_2)), &map3, &configured, &readable);
        assert_eq!((failed.state, failed.detail.as_str()), (ActivityLogCoverageState::Unreadable, "workspace_query_failed"));
        let read_err = classify(Err("http 403"));
        assert_eq!(read_err.state, ActivityLogCoverageState::Unreadable, "fail closed");

        let event_hub_only = json!({"value": [{"properties": {"eventHubAuthorizationRuleId": "/x", "storageAccountId": "/y"}}]});
        assert!(diagnostic_settings_la_workspaces(&event_hub_only).is_empty());
        assert_eq!(classify(Ok(&event_hub_only)).state, ActivityLogCoverageState::Unrouted);
        assert_eq!(classify(Ok(&json!({"value": []}))).state, ActivityLogCoverageState::Unrouted);
        let disabled = json!({"value": [{"properties": {"workspaceId": LAW_1, "logs": [{"category": "Administrative", "enabled": false}]}}]});
        assert_eq!(classify(Ok(&disabled)).state, ActivityLogCoverageState::Unrouted);
        // Two destinations: any readable one covers.
        let both = json!({"value": [{"properties": {"workspaceId": LAW_2}}, {"properties": {"workspaceId": LAW_1}}]});
        assert_eq!(classify(Ok(&both)).state, ActivityLogCoverageState::Covered);

        assert!(subscription_diagnostic_settings_path("../x").is_none());
        assert!(subscription_diagnostic_settings_path(SUB_A)
            .is_some_and(|p| p.ends_with("/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview")));
    }

    #[tokio::test]
    async fn weekly_coverage_feeds_engine_readiness_and_alerts_once_per_change() {
        let src = Arc::new(MockSource::default());
        src.set_arg(ARG_LOG_ANALYTICS_WORKSPACES_KQL, Ok(vec![json!({"id": LAW_1, "customerId": "ws-1"})]));
        src.set_arm(
            &format!("/subscriptions/{SUB_A}/providers/Microsoft.Insights/diagnosticSettings"),
            Ok(json!({"value": [{"properties": {"workspaceId": LAW_1}}]})),
        );
        src.set_arm(
            &format!("/subscriptions/{SUB_B}/providers/Microsoft.Insights/diagnosticSettings"),
            Ok(json!({"value": [{"properties": {"eventHubAuthorizationRuleId": "/eh"}}]})),
        );
        // B's log cannot be read from ARM either; otherwise the missing routing would not matter.
        src.set_arm(&format!("/subscriptions/{SUB_B}/providers/Microsoft.Insights/eventtypes"), Err(String::from("http 403")));
        let st = state(&["ws-1"], &[SUB_A, SUB_B], src.clone());
        st.run_weekly_lane_with(src.as_ref(), T0).await;
        let cov = st.coverage.read().await.report.clone().expect("coverage stored");
        assert_eq!(cov.count(ActivityLogCoverageState::Covered), 1);
        assert_eq!(cov.count(ActivityLogCoverageState::Unrouted), 1);
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 1);

        // Same non-covered set => no second alert.
        st.run_weekly_lane_with(src.as_ref(), T0 + 1_000).await;
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 1);

        // Fast lane: exactly one abstained carrier finding for the unrouted subscription.
        src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![activity_row(&format_iso_utc(T0))]));
        let r = st.run_fast_lane_with(src.as_ref(), T0 + 60_000).await.expect("report");
        let carriers: Vec<_> = r.findings.iter().filter(|f| f.actor == ACTIVITY_LOG_COVERAGE_ACTOR).collect();
        assert_eq!(carriers.len(), 1);
        assert_eq!(carriers[0].subscription_id, SUB_B);
        assert!(carriers[0].evidence.iter().any(|e| e == "abstain_reason=activity_log_not_routed"));
        let readiness = st.build_readiness_report().await;
        assert!(readiness.advisories.iter().any(|a| a.code == ACTIVITY_LOG_COVERAGE_GAP_ADVISORY));

        // Set changes (B now routes to an unreadable workspace) => one more alert.
        src.set_arm(
            &format!("/subscriptions/{SUB_B}/providers/Microsoft.Insights/diagnosticSettings"),
            Ok(json!({"value": [{"properties": {"workspaceId": LAW_2}}]})),
        );
        st.run_weekly_lane_with(src.as_ref(), T0 + 2_000).await;
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 2);
        let cov2 = st.coverage.read().await.report.clone().unwrap();
        assert_eq!(cov2.count(ActivityLogCoverageState::Unreadable), 1);
        assert!(coverage_gap_digest(&cov2).is_some());

        // Fully covered => no alert, no advisory, digest cleared.
        src.set_arm(
            &format!("/subscriptions/{SUB_B}/providers/Microsoft.Insights/diagnosticSettings"),
            Ok(json!({"value": [{"properties": {"workspaceId": LAW_1}}]})),
        );
        st.run_weekly_lane_with(src.as_ref(), T0 + 3_000).await;
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 2);
        assert!(st.coverage.read().await.alerted_digest.is_none());
        assert!(!st
            .build_readiness_report()
            .await
            .advisories
            .iter()
            .any(|a| a.code == ACTIVITY_LOG_COVERAGE_GAP_ADVISORY));
    }

    #[tokio::test]
    async fn a_corrected_setting_counts_at_the_next_baseline_run_and_reads_only_the_gaps() {
        let setting = |sub: &str| format!("/subscriptions/{sub}/providers/Microsoft.Insights/diagnosticSettings");
        let reads = |src: &MockSource, sub: &str| src.calls().iter().filter(|c| c.contains(&setting(sub))).count();
        let to = |law: &str| Ok(json!({"value": [{"properties": {"workspaceId": law}}]}));
        const SUB_C: &str = "00000000-0000-0000-0000-0000000000cc";
        let src = Arc::new(MockSource::default());
        src.set_arg(ARG_LOG_ANALYTICS_WORKSPACES_KQL, Ok(vec![json!({"id": LAW_1, "customerId": "ws-1"})]));
        src.set_arm(&setting(SUB_A), to(LAW_1));
        src.set_arm(&setting(SUB_B), Ok(json!({"value": []})));
        src.set_arm(&setting(SUB_C), Ok(json!({"value": []})));
        let st = state(&["ws-1"], &[SUB_A, SUB_B, SUB_C], src.clone());
        // Nothing stored yet: the first run checks every subscription.
        st.recheck_activity_log_gaps(src.as_ref(), T0).await;
        let count = |c: &ActivityLogCoverageReport| (c.count(ActivityLogCoverageState::Covered), c.count(ActivityLogCoverageState::Unrouted));
        assert_eq!(count(&st.coverage.read().await.report.clone().unwrap()), (1, 2));
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 1);

        // B is corrected, C gives no answer: B counts, C keeps its state, and nothing is alerted.
        src.set_arm(&setting(SUB_B), to(LAW_1));
        src.set_arm(&setting(SUB_C), Err(String::from("http 503")));
        st.recheck_activity_log_gaps(src.as_ref(), T0 + 900_000).await;
        assert_eq!(count(&st.coverage.read().await.report.clone().unwrap()), (2, 1));
        assert_eq!(st.lane_metrics.read().await.activity_log_coverage_alerts_emitted, 1);
        assert_eq!((reads(&src, SUB_A), reads(&src, SUB_B), reads(&src, SUB_C)), (1, 2, 2));

        // Everything covered: the next run asks Azure nothing at all.
        src.set_arm(&setting(SUB_C), to(LAW_1));
        st.recheck_activity_log_gaps(src.as_ref(), T0 + 1_800_000).await;
        let asked = src.calls().len();
        st.recheck_activity_log_gaps(src.as_ref(), T0 + 2_700_000).await;
        assert_eq!((count(&st.coverage.read().await.report.clone().unwrap()), src.calls().len()), ((3, 0), asked));
        assert!(st.coverage.read().await.alerted_digest.is_none());
    }

    #[tokio::test]
    async fn unreadable_probe_marks_routed_subscriptions_unreadable() {
        let src = Arc::new(MockSource::default());
        src.set_arg(ARG_LOG_ANALYTICS_WORKSPACES_KQL, Ok(vec![json!({"id": LAW_1, "customerId": "ws-1"})]));
        src.set_arm(
            &format!("/subscriptions/{SUB_A}/providers/Microsoft.Insights/diagnosticSettings"),
            Ok(json!({"value": [{"properties": {"workspaceId": LAW_1}}]})),
        );
        src.fail_workspace("ws-1", "http 403");
        let st = state(&["ws-1"], &[SUB_A], src.clone());
        st.run_weekly_lane_with(src.as_ref(), T0).await;
        let cov = st.coverage.read().await.report.clone().unwrap();
        assert_eq!(cov.subscriptions[0].state, ActivityLogCoverageState::Unreadable);
        assert_eq!(cov.subscriptions[0].detail, "workspace_query_failed");
    }
}

#[test]
fn a_source_without_any_record_is_told_apart_from_a_few_undecided_ones() {
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
        evaluate_mandatory_monitoring_readiness, MandatoryMonitoringReport, MandatoryMonitoringRuntimeContext,
    };
    let (blind, partly) = (String::from("fdai.mon.ex-10"), String::from("fdai.mon.ex-07"));
    let mut report = MandatoryMonitoringReport {
        control_statuses: BTreeMap::from([
            (blind.clone(), MandatoryEvaluationStatus::Unobserved),
            (partly.clone(), MandatoryEvaluationStatus::Compliant),
        ]),
        ..MandatoryMonitoringReport::default()
    };
    let abstention = LaneAbstention { source: String::from("test"), reason: String::from("source_unreadable"), controls: vec![blind.clone(), partly] };
    for _ in 0..2 {
        lanes::abstain_controls(&mut report, &abstention, T0);
    }
    let context = MandatoryMonitoringRuntimeContext { observer_enabled: true, last_report: Some(report), ..Default::default() };
    let ready = evaluate_mandatory_monitoring_readiness(&MandatoryMonitoringPolicy::default(), &context);
    let unread: Vec<_> = ready.controls.iter().filter(|c| c.nothing_read).map(|c| c.control_id.clone()).collect();
    assert_eq!(unread, [blind]);
}

#[path = "late_order_tests.rs"]
mod late_order_tests;
