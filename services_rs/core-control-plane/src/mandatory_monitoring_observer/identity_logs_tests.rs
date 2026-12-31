// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mandatory account controls judged from Microsoft Graph, without any network.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    IdentityRecordKind as Kind, IdentityRecordSource as Source, MandatoryEvaluationStatus as Status,
    MandatoryMonitoringPolicy, MandatoryMonitoringReport,
};
use fdai_domain_core::subscription_security_shield::entra_signin_detector::parse_iso8601_utc_ms;
use fdai_http_runtime::serde_json::{json, Value};

use super::super::collectors::{format_iso_utc, LA_SIGNIN_15M_KQL};
use super::super::source_windows::same_query;
use super::super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource, SourceFuture};
use super::super::{MandatoryCollectionConfig, MandatoryMonitoringObserverConfig, MandatoryMonitoringObserverState};

/// 2026-06-01T00:00:00Z
const T0: i64 = 1_780_272_000_000;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

/// A small Entra ID: answers by time and filter, newest first and in pages, as Graph does.
#[derive(Default)]
struct Tenant {
    beta: Mutex<Vec<Value>>,
    audits: Mutex<Vec<Value>>,
    /// Path prefix -> error.
    refused: Mutex<BTreeMap<String, String>>,
    page: Option<usize>,
    /// Rows of the Log Analytics table count and of the sign-in query.
    tables: Mutex<Vec<Value>>,
    la_signins: Mutex<Vec<Value>>,
    paths: Mutex<Vec<String>>,
}

fn part<'a>(filter: &'a str, word: &str) -> &'a str {
    filter.split(word).nth(1).and_then(|r| r.split(' ').next()).unwrap_or("")
}

impl Tenant {
    fn refuse(&self, prefix: &str, error: &str) {
        self.refused.lock().unwrap().insert(String::from(prefix), String::from(error));
    }
    fn add(&self, record: Value) {
        self.beta.lock().unwrap().push(record);
    }
    fn asked(&self, what: &str) -> usize {
        self.paths.lock().unwrap().iter().filter(|p| p.contains(what)).count()
    }

    fn answer(&self, path: &str) -> Result<Value, String> {
        super::validate_graph_path(path).map_err(String::from)?;
        self.paths.lock().unwrap().push(String::from(path));
        if let Some((_, e)) = self.refused.lock().unwrap().iter().find(|(p, _)| path.contains(p.as_str())) {
            return Err(e.clone());
        }
        let plain = path.replace("%20", " ");
        let (query, skip) = plain.split_once("&$skip=").unwrap_or((&plain, "0"));
        let skip: usize = skip.parse().unwrap();
        let (since, until) = (part(query, " ge "), part(query, " le "));
        let (records, field) = if query.contains("directoryAudits") {
            (self.audits.lock().unwrap().clone(), "activityDateTime")
        } else if query.contains("riskDetections") {
            (Vec::new(), "detectedDateTime")
        } else {
            (self.beta.lock().unwrap().clone(), "createdDateTime")
        };
        let kind = query.split("t eq '").nth(1).and_then(|k| k.split('\'').next());
        let v1 = query.starts_with("/v1.0/auditLogs/signIns");
        let mut found: Vec<Value> = records
            .into_iter()
            .filter(|r| r[field].as_str().is_some_and(|at| at >= since && at <= until))
            .filter(|r| if v1 { r["signInEventTypes"][0] == "interactiveUser" } else { kind.map_or(true, |k| r["signInEventTypes"][0] == k) })
            .filter(|r| !query.contains("errorCode eq 0") || r["status"]["errorCode"] == 0)
            .filter(|r| {
                !query.contains("eq 'ropc'")
                    || r["authenticationProtocol"] == "ropc"
                    || ["medium", "high"].contains(&r["riskLevelDuringSignIn"].as_str().unwrap_or(""))
            })
            .map(|mut r| {
                if v1 {
                    let o = r.as_object_mut().unwrap();
                    for beta_only in ["authenticationProtocol", "authenticationRequirement", "signInEventTypes"] {
                        o.remove(beta_only);
                    }
                }
                r
            })
            .collect();
        found.sort_by(|a, b| b[field].as_str().cmp(&a[field].as_str()));
        let page = self.page.unwrap_or(500);
        let more = found.len() > skip + page;
        let rows: Vec<Value> = found.into_iter().skip(skip).take(page).collect();
        let mut out = json!({ "value": rows });
        if more {
            out["@odata.nextLink"] = json!(format!("https://graph.microsoft.com{}&$skip={}", query.replace(' ', "%20"), skip + page));
        }
        Ok(out)
    }
}

impl MandatoryTelemetrySource for Tenant {
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], _k: &'a str) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn query_log_analytics<'a>(&'a self, _w: &'a str, kql: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        let rows = if kql.starts_with("union withsource=TableName") {
            self.tables.lock().unwrap().clone()
        } else if same_query(LA_SIGNIN_15M_KQL, kql) {
            self.la_signins.lock().unwrap().clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(rows) })
    }
    fn arm_get<'a>(&'a self, _p: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!({"value": []})) })
    }
    fn arm_list_appsettings<'a>(&'a self, _r: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn graph_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        let answer = self.answer(path);
        Box::pin(async move { answer })
    }
    fn kudu_get<'a>(&'a self, _r: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!([])) })
    }
}

fn state(src: &Arc<Tenant>) -> MandatoryMonitoringObserverState {
    let config = MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: true,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: None,
    };
    MandatoryMonitoringObserverState::new(config)
        .with_collection_config(MandatoryCollectionConfig {
            subscriptions: vec![String::from("sub-1")],
            workspace_ids: vec![String::from("ws-1")],
            ..MandatoryCollectionConfig::default()
        })
        .with_telemetry_source(src.clone())
}

fn signin(kind: &str, id: &str, at: i64, user: &str, ip: &str, code: i64) -> Value {
    json!({
        "id": id, "createdDateTime": format_iso_utc(at), "userPrincipalName": user, "ipAddress": ip,
        "appDisplayName": "Office 365", "appId": "app-1", "clientAppUsed": "Browser",
        "signInEventTypes": [kind], "authenticationProtocol": "none",
        "authenticationRequirement": "multiFactorAuthentication", "conditionalAccessStatus": "success",
        "riskLevelDuringSignIn": "none", "riskState": "none", "status": {"errorCode": code},
        "location": {"countryOrRegion": "KR", "geoCoordinates": {"latitude": 37.5, "longitude": 127.0}},
    })
}

fn person(id: &str, at: i64, user: &str, ip: &str, code: i64) -> Value {
    signin("interactiveUser", id, at, user, ip, code)
}

fn status(r: &MandatoryMonitoringReport, control: &str) -> Option<Status> {
    r.control_statuses.get(&format!("fdai.mon.{control}")).copied()
}

fn violations(r: &MandatoryMonitoringReport, control: &str) -> usize {
    let id = format!("fdai.mon.{control}");
    r.findings.iter().filter(|f| f.control_id == id && f.status == Status::Violated).count()
}

async fn run(s: &MandatoryMonitoringObserverState, src: &Arc<Tenant>, now: i64) -> MandatoryMonitoringReport {
    s.run_baseline_lane_with(src.as_ref(), now).await.expect("report")
}

#[tokio::test]
async fn normal_sign_ins_from_graph_raise_nothing_and_count_as_watched() {
    let src = Arc::new(Tenant::default());
    for i in 0..5 {
        src.add(person(&format!("a{i}"), T0 - i * 5 * MINUTE, "kim@example.invalid", "203.0.113.5", 0));
    }
    let s = state(&src);
    let r = run(&s, &src, T0).await;
    for control in ["ex-01", "ex-02", "ex-07", "ex-13", "ex-14", "ex-15"] {
        assert_eq!(status(&r, control), Some(Status::Compliant), "{control}");
    }
    assert!(!r.findings.iter().any(|f| f.evidence.iter().any(|e| e.contains("SigninLogs"))), "an empty table is no silence here");
    let sources = s.identity_sources.read().await.clone();
    assert_eq!(sources.source_of(Kind::Interactive), Source::GraphBeta);
    assert_eq!(sources.source_of(Kind::DirectoryChange), Source::GraphV1);
}

#[tokio::test]
async fn password_spray_and_ropc_are_found_through_graph() {
    let spray = Arc::new(Tenant::default());
    for i in 0..15 {
        spray.add(person(&format!("s{i}"), T0 - 20 * MINUTE + i * MINUTE, &format!("user{i}@example.invalid"), "198.51.100.7", 50126));
    }
    assert!(violations(&run(&state(&spray), &spray, T0).await, "ex-01") > 0, "spray");

    let ropc = Arc::new(Tenant::default());
    for i in 0..15 {
        let mut r = signin("nonInteractiveUser", &format!("r{i}"), T0 - 20 * MINUTE + i * MINUTE, &format!("user{i}@example.invalid"), "198.51.100.7", 50126);
        r["authenticationProtocol"] = json!("ropc");
        ropc.add(r);
    }
    assert!(violations(&run(&state(&ropc), &ropc, T0).await, "ex-01") > 0, "ropc");
}

#[tokio::test]
async fn a_sign_in_without_mfa_is_found_but_a_token_refresh_is_not() {
    let src = Arc::new(Tenant::default());
    let mut refresh = signin("nonInteractiveUser", "n1", T0 - 5 * MINUTE, "lee@example.invalid", "203.0.113.5", 0);
    refresh["authenticationRequirement"] = json!("singleFactorAuthentication");
    refresh["riskLevelDuringSignIn"] = json!("medium");
    src.add(refresh.clone());
    let s = state(&src);
    assert_eq!(violations(&run(&s, &src, T0).await, "ex-02"), 0);
    let mut plain = person("p1", T0 + 5 * MINUTE, "lee@example.invalid", "203.0.113.5", 0);
    plain["authenticationRequirement"] = json!("singleFactorAuthentication");
    src.add(plain);
    assert_eq!(violations(&run(&s, &src, T0 + 10 * MINUTE).await, "ex-02"), 1);
}

#[tokio::test]
async fn without_beta_v1_still_finds_a_spray_and_does_not_call_the_rest_normal() {
    let src = Arc::new(Tenant::default());
    src.refuse("/beta/", "graph_http_403");
    let s = state(&src);
    let r = run(&s, &src, T0).await;
    assert_eq!(status(&r, "ex-01"), Some(Status::Abstained));
    assert_eq!(status(&r, "ex-02"), Some(Status::Abstained));
    assert_eq!(status(&r, "ex-07"), Some(Status::Compliant));
    let readiness = s.build_readiness_report().await;
    let codes: Vec<&str> = readiness.advisories.iter().map(|a| a.code.as_str()).collect();
    assert!(codes.contains(&"identity_records_without_protocol") && codes.contains(&"identity_records_not_readable"), "{codes:?}");
    for i in 0..15 {
        src.add(person(&format!("s{i}"), T0 + i * MINUTE, &format!("user{i}@example.invalid"), "198.51.100.7", 50126));
    }
    assert!(violations(&run(&s, &src, T0 + 16 * MINUTE).await, "ex-01") > 0);
}

#[tokio::test]
async fn without_any_permission_nothing_looks_normal() {
    let src = Arc::new(Tenant::default());
    src.refuse("/", "graph_http_403");
    let s = state(&src);
    let r = run(&s, &src, T0).await;
    for control in ["ex-01", "ex-02", "ex-07", "ex-08", "ex-13", "ex-14", "ex-15"] {
        assert_ne!(status(&r, control), Some(Status::Compliant), "{control}");
    }
    assert!(s.lane_status.read().await["baseline_anomaly"].source_errors.is_empty(), "not connected is no failed read");
}

#[tokio::test]
async fn a_table_in_log_analytics_is_not_read_from_graph_as_well() {
    let src = Arc::new(Tenant::default());
    *src.tables.lock().unwrap() = Kind::ALL.iter().map(|k| json!({"TableName": k.table(), "Rows": 9})).collect();
    let s = state(&src);
    run(&s, &src, T0).await;
    assert_eq!(src.paths.lock().unwrap().len(), 0);
    // Only the interactive table stays: the others come from Graph, a quiet one keeps its source when Graph refuses.
    src.tables.lock().unwrap().truncate(1);
    src.refuse("directoryAudits", "graph_http_403");
    run(&s, &src, T0 + 15 * MINUTE).await;
    assert_eq!(src.asked("interactiveUser"), 0);
    assert!(src.asked("nonInteractiveUser") > 0);
    let sources = s.identity_sources.read().await.clone();
    assert_eq!(sources.source_of(Kind::DirectoryChange), Source::LogAnalytics);
    assert!(!sources.replaces_table("AuditLogs"));
}

#[tokio::test]
async fn a_failed_read_is_said_and_made_up_for() {
    let src = Arc::new(Tenant { page: Some(4), ..Tenant::default() });
    let s = state(&src);
    run(&s, &src, T0).await;
    src.refuse("/", "graph_http_503");
    for i in 0..15 {
        src.add(person(&format!("s{i}"), T0 + 2 * HOUR + i * MINUTE, &format!("user{i}@example.invalid"), "198.51.100.7", 50126));
    }
    let r = run(&s, &src, T0 + 3 * HOUR).await;
    assert_eq!(status(&r, "ex-01"), Some(Status::Abstained));
    assert_eq!(status(&r, "ex-13"), Some(Status::Abstained));
    src.refused.lock().unwrap().clear();
    // Judged as an earlier group, so it is counted through the alerts.
    let before = s.lane_metrics.read().await.operational_alerts_emitted;
    run(&s, &src, T0 + 9 * HOUR).await;
    assert!(s.lane_metrics.read().await.operational_alerts_emitted > before);
    let after = s.lane_metrics.read().await.operational_alerts_emitted;
    run(&s, &src, T0 + 9 * HOUR + 15 * MINUTE).await;
    assert_eq!(s.lane_metrics.read().await.operational_alerts_emitted, after, "no repeat");
}

#[tokio::test]
async fn after_a_stop_the_newest_sign_ins_come_first_and_the_missed_ones_are_judged_as_well() {
    let spray = |src: &Tenant, start: i64, ip: &str| {
        for i in 0..15 {
            src.add(person(&format!("{ip}-{i}"), start + i * MINUTE, &format!("user{i}@example.invalid"), ip, 50126));
        }
    };
    let back = T0 + 30 * HOUR;
    // In the missed time, across the border of the newest part, and just now.
    for start in [T0 + 9 * HOUR, back - 95 * MINUTE - 7 * MINUTE, back - 67 * MINUTE, back - 20 * MINUTE] {
        let src = Arc::new(Tenant::default());
        let s = state(&src);
        run(&s, &src, T0).await;
        spray(&src, start, "198.51.100.7");
        src.paths.lock().unwrap().clear();
        assert!(violations(&run(&s, &src, back).await, "ex-01") > 0, "{}", (start - T0) / MINUTE);
        let windows: Vec<String> = src.paths.lock().unwrap().iter().filter(|p| p.contains("'interactiveUser'")).cloned().collect();
        let since: Vec<String> = windows.iter().map(|p| part(&p.replace("%20", " "), " ge ").to_string()).collect();
        assert!(since.len() > 4 && since[1..].iter().all(|at| *at < since[0]), "{since:?}");
        assert!(since[1..].windows(2).all(|w| w[0] <= w[1]), "the missed time is read in order: {since:?}");
        let told = s.lane_metrics.read().await.operational_alerts_emitted;
        run(&s, &src, back + 15 * MINUTE).await;
        assert_eq!(s.lane_metrics.read().await.operational_alerts_emitted, told, "told once");
    }
    // A journey that began and ended in the missed time.
    let src = Arc::new(Tenant::default());
    let s = state(&src);
    run(&s, &src, T0).await;
    src.add(person("home", T0 + 9 * HOUR, "park@example.invalid", "203.0.113.5", 0));
    let mut far = person("far", T0 + 11 * HOUR, "park@example.invalid", "192.0.2.77", 0);
    far["location"] = json!({"countryOrRegion": "BR", "geoCoordinates": {"latitude": -23.5, "longitude": -46.6}});
    src.add(far);
    src.add(person("home-again", back - 10 * MINUTE, "park@example.invalid", "203.0.113.5", 0));
    run(&s, &src, back).await;
    let told = s.lane_metrics.read().await.operational_alerts_emitted;
    assert_eq!(told, 1, "the report shows the newest sign-ins, the alert says what was missed");
    run(&s, &src, back + 15 * MINUTE).await;
    assert_eq!(s.lane_metrics.read().await.operational_alerts_emitted, told);
}

#[tokio::test]
async fn a_trip_between_two_reads_is_seen_also_after_a_restart() {
    let src = Arc::new(Tenant::default());
    src.add(person("home", T0 - 3 * HOUR, "park@example.invalid", "203.0.113.5", 0));
    let mut far = person("far", T0 - 5 * MINUTE, "park@example.invalid", "192.0.2.77", 0);
    far["location"] = json!({"countryOrRegion": "BR", "geoCoordinates": {"latitude": -23.5, "longitude": -46.6}});
    src.add(far);
    assert!(violations(&run(&state(&src), &src, T0).await, "ex-01") > 0, "history of a fresh start");

    let s = state(&src);
    src.beta.lock().unwrap().pop();
    let quiet = run(&s, &src, T0 - 2 * HOUR - 50 * MINUTE).await;
    assert_eq!(violations(&quiet, "ex-01"), 0);
    let mut later = person("later", T0 - 5 * MINUTE, "park@example.invalid", "192.0.2.77", 0);
    later["location"] = json!({"countryOrRegion": "BR", "geoCoordinates": {"latitude": -23.5, "longitude": -46.6}});
    src.add(later);
    assert!(violations(&run(&s, &src, T0).await, "ex-01") > 0, "remembered from the read before");
}

#[tokio::test]
async fn failed_service_principal_sign_ins_do_not_become_known_addresses() {
    let src = Arc::new(Tenant::default());
    for (id, ip, code) in [("1", "203.0.113.5", 0), ("2", "203.0.113.5", 0), ("3", "198.51.100.9", 7000215)] {
        let mut r = signin("servicePrincipal", id, T0 - 5 * MINUTE, "", ip, code);
        r["servicePrincipalId"] = json!("sp-1");
        r["resourceDisplayName"] = json!("Azure Resource Manager");
        src.add(r);
    }
    let s = state(&src);
    run(&s, &src, T0).await;
    let known = fdai_http_runtime::serde_json::to_string(&*s.learned.read().await).unwrap();
    assert!(known.contains("203.0.113.5") && !known.contains("198.51.100.9"), "{known}");
}

#[tokio::test]
async fn a_build_job_with_ever_new_addresses_is_quiet_but_a_stolen_secret_is_not() {
    let src = Arc::new(Tenant::default());
    let job = |id: usize, sp: &str, federated: &str, at: i64| {
        let mut r = signin("servicePrincipal", &format!("{sp}{id}"), at, "", &format!("20.0.{id}.9"), 0);
        r["servicePrincipalId"] = json!(sp);
        r["resourceDisplayName"] = json!("Azure Resource Manager");
        r["federatedCredentialId"] = json!(federated);
        r
    };
    let s = state(&src);
    let mut found = 0;
    for day in 0..20 {
        let now = T0 + day * 24 * HOUR;
        src.add(job(day as usize, "build", "fic-1", now - 5 * MINUTE));
        // The same machine every day, until its secret is used from elsewhere on the last day.
        let mut fixed = job(if day == 19 { 99 } else { 200 }, "app", "", now - 5 * MINUTE);
        fixed["id"] = json!(format!("app{day}"));
        src.add(fixed);
        let r = run(&s, &src, now).await;
        for f in r.findings.iter().filter(|f| f.control_id == "fdai.mon.ex-08" && f.status == Status::Violated) {
            assert_eq!(f.actor, "app", "day {day}: {f:?}");
            assert!(day == 0 || day == 19, "day {day}");
            found += 1;
        }
    }
    assert_eq!(found, 2, "the first outside address and the new one");
}

#[tokio::test]
async fn directory_changes_from_graph_reach_their_controls() {
    let src = Arc::new(Tenant::default());
    let audit = |name: &str, targets: Value| {
        json!({"id": name, "activityDateTime": format_iso_utc(T0 - 5 * MINUTE), "activityDisplayName": name, "result": "success",
            "initiatedBy": {"user": {"userPrincipalName": "admin@example.invalid", "ipAddress": "203.0.113.5"}, "app": null},
            "targetResources": targets})
    };
    src.audits.lock().unwrap().extend([
        audit("Add member to role", json!([{"id": "u1", "type": "User", "userPrincipalName": "new@example.invalid",
            "modifiedProperties": [{"displayName": "Role.DisplayName", "newValue": "\"Global Administrator\""}]}])),
        audit("Delete conditional access policy", json!([{"id": "p1", "type": "Policy", "displayName": "Require MFA"}])),
        audit("Add app role assignment grant to user", json!([{"id": "sp1", "type": "ServicePrincipal", "displayName": "app"}])),
        audit("Create application \u{2013} Certificates and secrets management ", json!([{"id": "a1", "type": "Application",
            "modifiedProperties": [{"displayName": "KeyDescription", "oldValue": "[]", "newValue": "[]"}]}])),
        audit("Update application \u{2013} Certificates and secrets management ", json!([{"id": "a2", "type": "Application",
            "modifiedProperties": [{"displayName": "KeyDescription", "oldValue": "[\"[KeyIdentifier=k1,KeyType=Password]\"]", "newValue": "[]"}]}])),
        audit("Add service principal credentials", json!([{"id": "sp1", "type": "ServicePrincipal", "displayName": "app"}])),
    ]);
    let r = run(&state(&src), &src, T0).await;
    let added = audit("Update application \u{2013} Certificates and secrets management ", json!([{"id": "a3", "type": "Application",
        "modifiedProperties": [{"displayName": "KeyDescription", "oldValue": "[\"[KeyIdentifier=k1,KeyType=Password]\"]",
            "newValue": "[\"[KeyIdentifier=k1,KeyType=Password]\",\"[KeyIdentifier=k2,KeyType=Password]\"]"}]}]));
    let other = Arc::new(Tenant::default());
    other.audits.lock().unwrap().push(added);
    assert_eq!(violations(&run(&state(&other), &other, T0).await, "ex-07"), 1, "a second key");
    for control in ["ex-02", "ex-07", "ex-13"] {
        assert_eq!(violations(&r, control), 1, "{control}: {:?}", r.findings);
    }
}

#[test]
fn only_the_known_reports_may_be_asked() {
    for ok in ["/beta/auditLogs/signIns?$top=1", "/v1.0/identityProtection/riskDetections?$filter=x"] {
        assert!(super::validate_graph_path(ok).is_ok());
    }
    for bad in ["/v1.0/users?$top=1", "https://evil.invalid/beta/auditLogs/signIns?x", "/beta/auditLogs/signIns/../../users?x", "/beta/auditLogs/signIns"] {
        assert!(super::validate_graph_path(bad).is_err(), "{bad}");
    }
    let link = json!({"@odata.nextLink": "https://evil.invalid/beta/auditLogs/signIns?$skiptoken=a"});
    assert_eq!(super::next_page(&link).as_deref(), Some("/beta/auditLogs/signIns?$skiptoken=a"), "the host is never taken over");
}

/// Judges recorded answers of a real tenant: `FDAI_GRAPH_REPLAY` names the file. Prints counts only.
#[tokio::test]
#[ignore = "needs a recording: set FDAI_GRAPH_REPLAY"]
async fn replay_recorded_graph_answers() {
    let Ok(path) = std::env::var("FDAI_GRAPH_REPLAY") else {
        return println!("skipped: FDAI_GRAPH_REPLAY is not set");
    };
    let file = std::fs::read(path).expect("recording");
    let recorded: Value = fdai_http_runtime::serde_json::from_slice(&file).expect("json");
    let list = |k: &str| recorded[k].as_array().cloned().unwrap_or_default();
    let src = Arc::new(Tenant::default());
    for k in ["interactiveUser", "nonInteractiveUser", "servicePrincipal", "managedIdentity"] {
        src.beta.lock().unwrap().extend(list(k));
    }
    *src.audits.lock().unwrap() = list("aud");
    let times = |records: &[Value], field: &str| -> Vec<i64> {
        records.iter().filter_map(|r| r[field].as_str().and_then(parse_iso8601_utc_ms)).collect()
    };
    let mut at = times(&src.beta.lock().unwrap(), "createdDateTime");
    at.extend(times(&src.audits.lock().unwrap(), "activityDateTime"));
    let (first, last) = (*at.iter().min().expect("records"), *at.iter().max().expect("records"));
    let s = state(&src);
    let mut found: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut now = first + 10 * MINUTE;
    while now <= last + 15 * MINUTE {
        let r = run(&s, &src, now).await;
        for f in r.findings.iter().filter(|f| f.status == Status::Violated) {
            let title = f.title_en.split(['(', '`']).next().unwrap_or("").to_string();
            if seen.insert((f.control_id.clone(), f.actor.clone(), f.source_ip.clone(), f.target_resource.clone(), f.event_time_ms)) {
                *found.entry((f.control_id.clone(), title + &f.evidence.first().filter(|e| e.starts_with("operation")).cloned().unwrap_or_default())).or_default() += 1;
            }
        }
        now += 15 * MINUTE;
    }
    println!("records {} hours {} alerts {}", at.len(), (last - first) / HOUR, s.lane_metrics.read().await.operational_alerts_emitted);
    for ((control, title), n) in found {
        println!("{control} {n} {title}");
    }
}
