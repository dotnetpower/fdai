// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented identities, documentation addresses (RFC 5737), and made-up resources only.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use fdai_domain_core::subscription_security_shield::breach_investigation::{
    AccessState, CoverageState as Cover, InvestigationReport, LinkState, Priority,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryMonitoringPolicy;
use fdai_http_runtime::axum::extract::{Query, State};
use fdai_http_runtime::axum::http::{HeaderMap, HeaderName, HeaderValue};
use fdai_http_runtime::axum::Json;
use fdai_http_runtime::pg_adapter::PgConnectionConfig;
use fdai_http_runtime::serde_json::json;

use super::super::telemetry_source::{KuduGetRequest, SourceFuture};
use super::super::{MandatoryCollectionConfig, MandatoryMonitoringObserverConfig, MandatoryObserverPersistence};
use super::report::{handle_investigation, handle_records, handle_reported, handle_step, StepEntry};
use super::*;
use crate::test_database::with_test_database;

const MINUTE: i64 = 60_000;
const SUB: &str = "00000000-0000-0000-0000-0000000000aa";
const TENANT: &str = "00000000-0000-0000-0000-0000000000ff";
const SUSPECT: (&str, &str) = ("user-a@contoso.example", "11111111-1111-1111-1111-111111111111");
const ADMIN: (&str, &str) = ("admin@contoso.example", "44444444-4444-4444-4444-444444444444");
const SUSPECT_IP: &str = "203.0.113.7";
const ADMIN_IP: &str = "198.51.100.20";
const LIST_AI: &str = "Microsoft.CognitiveServices/accounts/listKeys/action";
const NEW_AI_KEY: &str = "Microsoft.CognitiveServices/accounts/regenerateKey/action";
const ROLE: &str = "/subscriptions/00000000-0000-0000-0000-0000000000aa/providers/Microsoft.Authorization/roleDefinitions/role-1";

fn ai() -> String {
    format!("/subscriptions/{SUB}/resourceGroups/rg-test/providers/Microsoft.CognitiveServices/accounts/model")
}
fn disk() -> String {
    format!("/subscriptions/{SUB}/resourceGroups/rg-test/providers/Microsoft.Compute/disks/data")
}

/// A small Azure: logs that answer for the asked time only, resources, roles, and accounts.
#[derive(Default)]
struct Azure {
    /// `(log, time, record)`; the log is a subscription, a management group path, or `""`.
    log: Mutex<Vec<(String, i64, Value)>>,
    refused: Mutex<Vec<(String, String)>>,
    arm: Mutex<BTreeMap<String, Value>>,
    graph: Mutex<BTreeMap<String, Result<Value, String>>>,
    key_use: Mutex<Vec<Value>>,
    risk: Mutex<Vec<Value>>,
    vault: Mutex<Vec<Value>>,
    asked: Mutex<Vec<String>>,
}

fn decoded(path: &str) -> String {
    let mut out = Vec::new();
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&path[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn time_after(text: &str, mark: &str) -> Option<i64> {
    parse_iso8601_utc_ms(text.split(mark).nth(1)?.split('\'').next()?)
}

impl Azure {
    fn act(&self, at_ms: i64, who: (&str, &str), ip: &str, operation: &str, resource: &str, status: &str, body: Value) {
        let scope = resource.strip_prefix("/subscriptions/").map_or_else(
            || resource.split("/providers/Microsoft.Authorization").next().unwrap_or("").to_string(),
            |rest| rest.split('/').next().unwrap_or("").to_string(),
        );
        let id = format!("event-{at_ms}-{operation}-{resource}-{status}");
        self.log.lock().unwrap().push((scope, at_ms, json!({
            "eventTimestamp": format_iso_utc(at_ms), "eventDataId": id, "correlationId": id, "operationId": id,
            "operationName": {"value": operation}, "status": {"value": status},
            "subStatus": {"value": if status == "Failed" { "Forbidden" } else { "OK" }},
            "caller": who.0, "claims": {"http://schemas.microsoft.com/identity/claims/objectidentifier": who.1},
            "httpRequest": {"clientIpAddress": ip}, "resourceId": resource, "properties": {"requestbody": body.to_string()},
        })));
    }
    fn set(&self, path: &str, value: Value) {
        self.arm.lock().unwrap().insert(path.to_ascii_lowercase(), value);
    }
    fn refuse(&self, part: &str, error: &str) {
        self.refused.lock().unwrap().push((part.to_string(), error.to_string()));
    }
    fn used(&self, ip: &str, from_ms: i64, to_ms: i64, count: u32) {
        self.key_use.lock().unwrap().push(json!({"ResourceId": ai(), "CallerIp": ip, "Kind": "key", "Requests": count, "FirstTime": format_iso_utc(from_ms), "LastTime": format_iso_utc(to_ms)}));
    }
    fn compromised(&self, at_ms: i64) {
        self.risk.lock().unwrap().push(json!({"TimeGenerated": format_iso_utc(at_ms), "UserPrincipalName": SUSPECT.0, "IpAddress": SUSPECT_IP, "RiskEventType": "leakedCredentials", "RiskLevel": "high", "RiskState": "confirmedCompromised"}));
    }
    fn times_asked(&self, part: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|p| p.contains(part)).count()
    }

    fn answer(&self, path: &str) -> Result<Value, String> {
        super::super::telemetry_source::validate_arm_relative_path(path).map_err(String::from)?;
        let path = decoded(path);
        self.asked.lock().unwrap().push(path.clone());
        if let Some((_, e)) = self.refused.lock().unwrap().iter().find(|(p, _)| path.contains(p.as_str())) {
            return Err(e.clone());
        }
        if let Some((scope, _)) = path.split_once("/providers/Microsoft.Insights/eventtypes/management/values") {
            if path.contains("(resourceGroupName") || path.contains(" or ") {
                return Err(String::from("http 400: The filter property: (resourceGroupName is not supported."));
            }
            let scope = scope.trim_start_matches("/subscriptions/");
            let (from, to) = (time_after(&path, "eventTimestamp ge '").unwrap(), time_after(&path, "eventTimestamp le '").unwrap_or(i64::MAX));
            let log = self.log.lock().unwrap();
            let found: Vec<&Value> = log.iter().filter(|(s, at, _)| s == scope && (from..=to).contains(at)).map(|(_, _, v)| v).collect();
            return Ok(json!({"value": found}));
        }
        let place = path.split('?').next().unwrap().to_ascii_lowercase();
        let arm = self.arm.lock().unwrap();
        match arm.get(&place) {
            Some(found) => Ok(found.clone()),
            None if place.ends_with("s") && !place.contains("/roleassignments/") => Ok(json!({"value": []})),
            None => Err(String::from("http 404: ResourceNotFound")),
        }
    }
}

impl MandatoryTelemetrySource for Azure {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, kql: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        let rows = if kql.starts_with("let Ids") {
            self.key_use.lock().unwrap().clone()
        } else if kql.starts_with("let Who") {
            // As Azure would: only the people asked for.
            let who = kql.split("dynamic(").nth(1).unwrap().split(");").next().unwrap().to_ascii_lowercase();
            self.vault.lock().unwrap().iter().filter(|r| who.contains(&s(r, "Caller").to_ascii_lowercase())).cloned().collect()
        } else if kql.contains("AADUserRiskEvents") {
            self.risk.lock().unwrap().clone()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(rows) })
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        let answer = self.answer(path);
        Box::pin(async move { answer })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn graph_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        let allowed = super::super::identity_logs::validate_graph_path(path).map_err(String::from);
        let found = self.graph.lock().unwrap().iter().find(|(k, _)| path.starts_with(k.as_str())).map(|(_, v)| v.clone());
        Box::pin(async move { allowed.and_then(|()| found.unwrap_or_else(|| Ok(json!({"value": []})))) })
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(json!([])) })
    }
}

fn state(src: &Arc<Azure>, db: Option<PgConnectionConfig>) -> MandatoryMonitoringObserverState {
    let config = MandatoryMonitoringObserverConfig {
        enabled: true, scheduler_enabled: true, fast_lane_interval_secs: 300, baseline_lane_interval_secs: 900, weekly_drift_interval_secs: 604_800,
        policy: MandatoryMonitoringPolicy::default(), policy_source: String::from("test"), policy_load_error: None, webhook_secret_token: Some(String::from("tok")),
    };
    let state = match db {
        Some(cfg) => MandatoryMonitoringObserverState::new_with_persistence(config, MandatoryObserverPersistence::for_test(cfg)),
        None => MandatoryMonitoringObserverState::new(config),
    };
    state
        .with_collection_config(MandatoryCollectionConfig { subscriptions: vec![String::from(SUB)], workspace_ids: vec![String::from("ws-1")], ..MandatoryCollectionConfig::default() })
        .with_telemetry_source(src.clone())
}

async fn cycle(state: &MandatoryMonitoringObserverState, src: &Azure, now_ms: i64) {
    state.run_fast_lane_with(src, now_ms).await.unwrap();
    state.run_baseline_lane_with(src, now_ms).await.unwrap();
}

fn case(r: &InvestigationReport, topic: Topic) -> Case {
    let found: Vec<&Case> = r.cases.iter().filter(|c| c.topic == topic && c.succeeded > 0).collect();
    assert_eq!(found.len(), 1, "{topic:?}: {:#?}", r.cases);
    found[0].clone()
}

/// A person whose account was taken over reads a key, and Azure tells why it was allowed.
fn story(now: i64) -> Arc<Azure> {
    let src = Arc::new(Azure::default());
    src.act(now - 50 * MINUTE, SUSPECT, SUSPECT_IP, LIST_AI, &ai(), "Succeeded", json!({}));
    src.act(now - 49 * MINUTE, SUSPECT, SUSPECT_IP, "Microsoft.Compute/disks/beginGetAccess/action", &disk(), "Succeeded", json!({"access": "Read", "durationInSeconds": 864_000}));
    src.act(now - 48 * MINUTE, SUSPECT, SUSPECT_IP, "Microsoft.Storage/storageAccounts/listKeys/action", &format!("/subscriptions/{SUB}/resourceGroups/rg-test/providers/Microsoft.Storage/storageAccounts/closed"), "Failed", json!({}));
    src.compromised(now - 55 * MINUTE);
    src.set(&ai(), json!({"id": ai()}));
    src.set(&disk(), json!({"id": disk(), "properties": {"diskState": "ActiveSAS"}}));
    src.set(&format!("/subscriptions/{SUB}"), json!({"displayName": "Test subscription", "tenantId": TENANT}));
    let grant = json!({"id": format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleAssignments/a-1"), "properties": {
        "roleDefinitionId": ROLE, "principalId": "77777777-7777-7777-7777-777777777777", "scope": format!("/subscriptions/{SUB}"), "createdOn": format_iso_utc(now - 40 * DAY_MS)}});
    for place in [ai(), disk(), format!("/subscriptions/{SUB}")] {
        src.set(&format!("{place}/providers/Microsoft.Authorization/permissions"), json!({"value": [{"actions": ["*/read"], "notActions": []}]}));
        src.set(&format!("{place}/providers/Microsoft.Authorization/roleAssignments"), json!({"value": [grant]}));
    }
    src.set(ROLE, json!({"properties": {"roleName": "Cost viewer", "type": "CustomRole", "updatedOn": format_iso_utc(now - 2 * DAY_MS),
        "permissions": [{"actions": ["Microsoft.CognitiveServices/*", "Microsoft.Compute/disks/*"], "notActions": []}]}}));
    src.graph.lock().unwrap().insert(format!("/v1.0/users/{}", SUSPECT.1), Ok(json!({"accountEnabled": false, "signInSessionsValidFromDateTime": format_iso_utc(now - 10 * MINUTE)})));
    src
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_breach_is_followed_from_the_first_record_to_the_fix_across_a_restart() {
    with_test_database(|db| async move {
        let now = current_unix_ms();
        let src = story(now);
        src.used(SUSPECT_IP, now - 40 * MINUTE, now - 5 * MINUTE, 30);
        let first = state(&src, Some(db.cfg.clone()));
        assert!(first.hydrate_from_persistence().await);
        cycle(&first, src.as_ref(), now).await;
        // What the first cycle looked up is judged with the next one.
        cycle(&first, src.as_ref(), now + MINUTE).await;

        let r = first.investigation_report().await;
        let key = case(&r, Topic::SecretExposure);
        assert_eq!((key.verdict, key.succeeded, key.priority), (Verdict::ConfirmedBreach, 1, Priority::P1), "{key:#?}");
        assert!(key.reasons.iter().any(|x| x.code == "calls_go_on"), "{:#?}", key.reasons);
        let why = key.why_allowed.clone().unwrap();
        assert_eq!((why.state, why.ways[0].role.as_str(), why.ways[0].through_group, why.ways[0].inherited), (AccessState::Explained, "Cost viewer", true, true));
        assert_eq!((why.ways[0].granted_at_ms.is_some(), why.ways[0].role_changed_at_ms.is_some()), (true, true));
        assert_eq!(key.remediation.state, RemediationState::Open);
        assert_eq!(case(&r, Topic::TemporaryAccess).remediation.state, RemediationState::Open);
        assert_eq!((r.tenant_id.as_str(), r.subscriptions[SUB].as_str()), (TENANT, "Test subscription"));
        assert_eq!((r.accounts.len(), r.accounts[0].enabled, r.accounts[0].roles_left), (1, Some(false), Some(1)));
        assert!(r.accounts[0].sessions_revoked_at_ms.unwrap() > key.first_ms);
        assert_eq!((r.keys.len(), r.keys[0].use_is_visible, r.keys[0].last_used_ms.is_some()), (1, true, true));
        assert_eq!(r.incidents.iter().filter(|i| i.priority == Priority::P1).count(), 1);
        assert!(r.incidents[0].links.iter().any(|l| l.from == format!("address:{SUSPECT_IP}") && l.state == LinkState::Used));

        // A person promises something; nothing is proven by that.
        let entry = StepEntry { case_id: key.id.clone(), step: String::from("first_key_replaced"), owner: String::from("Key team"), due_ms: Some(now + DAY_MS), reported_done: true };
        first.enter_step(&entry, "operator@contoso.example").await.unwrap();
        assert!(first.note_report(&[]).await.unwrap() >= 2);
        // The first look had not seen the confirmation yet, and that correction stays on record.
        let corrected = key.history.clone();
        let alerts = first.lane_metrics.read().await.operational_alerts_emitted;
        assert!(alerts > 0);
        drop(first);

        // Core starts again and Azure returns the same records.
        let second = state(&src, Some(db.cfg.clone()));
        assert!(second.hydrate_from_persistence().await);
        cycle(&second, src.as_ref(), now + 2 * MINUTE).await;
        assert_eq!(second.lane_metrics.read().await.operational_alerts_emitted, 0, "nothing new happened");
        let key = case(&second.investigation_report().await, Topic::SecretExposure);
        assert_eq!((key.succeeded, key.evidence.iter().find(|e| e.operation.ends_with("/listkeys/action")).unwrap().count), (1, 1), "counted once");
        let step = &key.remediation.steps[0];
        assert_eq!((step.state, step.entered.owner.as_str(), step.entered.reported_by.as_str()), (RemediationState::Open, "Key team", "operator@contoso.example"));
        assert_eq!(key.last_report.unwrap().priority, Priority::P1);
        assert_eq!(key.history, corrected, "a restart corrects nothing");

        // One key is replaced, then the other, and the disk link is taken back.
        src.act(now + 3 * MINUTE, ADMIN, ADMIN_IP, NEW_AI_KEY, &ai(), "Succeeded", json!({"keyName": "Key1"}));
        cycle(&second, src.as_ref(), now + 5 * MINUTE).await;
        let key = case(&second.investigation_report().await, Topic::SecretExposure);
        assert_eq!(key.remediation.state, RemediationState::Partial, "one of two keys: {:#?}", key.remediation);
        src.act(now + 6 * MINUTE, ADMIN, ADMIN_IP, NEW_AI_KEY, &ai(), "Succeeded", json!({"keyName": "Key2"}));
        src.act(now + 6 * MINUTE, ADMIN, ADMIN_IP, "Microsoft.Compute/disks/endGetAccess/action", &disk(), "Succeeded", json!({}));
        cycle(&second, src.as_ref(), now + 9 * MINUTE).await;
        let r = second.investigation_report().await;
        let key = case(&r, Topic::SecretExposure);
        assert_eq!((key.remediation.state, key.remediation.steps[0].basis.as_str(), key.remediation.steps[0].done_by.as_str()), (RemediationState::Done, "activity_record", ADMIN.1));
        assert_eq!(case(&r, Topic::TemporaryAccess).remediation.state, RemediationState::Done);
        assert!(r.cases.iter().any(|c| c.verdict == Verdict::Response));
        assert_eq!(key.history.last().map(|h| (h.field.as_str(), h.to.as_str(), h.was_wrong)), Some(("remediation", "done", false)));

        // Only judgements and small facts are kept, no request body.
        let kept = db.query("SELECT string_agg(blob_json::text, '') FROM mandatory_monitoring_state_blobs WHERE blob_key LIKE 'investigation%'").await;
        assert!(!kept[0][0].contains("durationInSeconds") && !kept[0][0].contains("requestbody"));
    })
    .await;
}

#[tokio::test]
async fn the_past_becomes_cases_but_no_alerts() {
    let now = current_unix_ms();
    let src = Arc::new(Azure::default());
    let old = format!("/subscriptions/{SUB}/resourceGroups/rg-test/providers/Microsoft.Storage/storageAccounts/old");
    src.act(now - 30 * HOUR_MS, SUSPECT, SUSPECT_IP, "Microsoft.Storage/storageAccounts/listKeys/action", &old, "Succeeded", json!({}));
    let state = state(&src, None);
    cycle(&state, src.as_ref(), now).await;
    let r = state.investigation_report().await;
    assert_eq!(case(&r, Topic::SecretExposure).succeeded, 1);
    assert_eq!(state.lane_metrics.read().await.operational_alerts_emitted, 0);
    let looked_back = r.looked_back_to_ms;
    assert!(looked_back < now - 40 * HOUR_MS && looked_back > now - 60 * HOUR_MS, "four parts of half a day: {}", (now - looked_back) / HOUR_MS);
    // The next cycle goes on from there and counts nothing twice.
    cycle(&state, src.as_ref(), now + 15 * MINUTE).await;
    let r = state.investigation_report().await;
    assert_eq!(case(&r, Topic::SecretExposure).succeeded, 1);
    assert!(r.looked_back_to_ms < looked_back);

    // A part that fails is read again; nothing older counts as read before it.
    src.refuse(&format!("/subscriptions/{SUB}/providers/Microsoft.Insights"), "http 503");
    let stuck = r.looked_back_to_ms;
    state.run_baseline_lane_with(src.as_ref(), now + 30 * MINUTE).await;
    assert_eq!(state.investigation_report().await.looked_back_to_ms, stuck);
}

#[tokio::test]
async fn logs_above_the_subscriptions_are_read_and_a_refusal_is_a_gap() {
    let now = current_unix_ms();
    let src = Arc::new(Azure::default());
    let group = "/providers/Microsoft.Management/managementGroups/mg-test";
    src.set("/providers/Microsoft.Management/managementGroups", json!({"value": [{"name": "mg-test"}]}));
    src.act(now - 9 * MINUTE, SUSPECT, SUSPECT_IP, "Microsoft.Authorization/policyAssignments/delete", &format!("{group}/providers/Microsoft.Authorization/policyAssignments/deny-public"), "Succeeded", json!({}));
    src.act(now - 8 * MINUTE, SUSPECT, SUSPECT_IP, "Microsoft.Authorization/elevateAccess/action", "/providers/Microsoft.Authorization", "Succeeded", json!({}));
    let state = state(&src, None);
    state.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    state.run_fast_lane_with(src.as_ref(), now + 5 * MINUTE).await.unwrap();
    let r = state.investigation_report().await;
    let codes: BTreeSet<&str> = r.cases.iter().flat_map(|c| c.reasons.iter().map(|x| x.code.as_str())).collect();
    assert!(codes.contains("policy_changed") && codes.contains("access_elevated"), "{:#?}", r.cases);
    assert!(r.cases.iter().all(|c| c.succeeded == 1), "the overlap counts nothing twice");
    assert!(state.lane_metrics.read().await.operational_alerts_emitted > 0);
    let of = |r: &InvestigationReport, code: &str| r.coverage.iter().find(|s| s.source == code).unwrap().clone();
    assert_eq!((of(&r, "management_group_log").state, of(&r, "tenant_log").state), (Cover::Observed, Cover::Observed));
    assert_eq!(of(&r, "tenant_log").collections[0].rows, Some(1));

    // Records of such a case are read where they are.
    let case = r.cases.iter().find(|c| c.reasons.iter().any(|x| x.code == "policy_changed")).unwrap();
    let records = state.read_case_records(src.as_ref(), &case.id).await.unwrap();
    assert!(records.complete, "{records:#?}");
    assert_eq!((records.records.len(), records.records[0].address.as_str()), (1, SUSPECT_IP));

    let src = Arc::new(Azure::default());
    src.refuse("/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter=eventTimestamp ge", "http 403: AuthorizationFailed for client 'name'");
    let state = super::tests::state(&src, None);
    state.run_fast_lane_with(src.as_ref(), now).await;
    let r = state.investigation_report().await;
    let tenant = of(&r, "tenant_log");
    assert_eq!((tenant.state, tenant.collections[0].why_not.as_str(), tenant.enable.is_empty()), (Cover::NotConnected, "read_refused", false));
    assert!(!r.may_say_nothing_found());
    assert!(!serde_json::to_string(&r).unwrap().contains("client 'name'"), "an answer of Azure is not passed on");
}

#[tokio::test]
async fn an_act_that_the_lane_and_the_alert_both_bring_counts_once() {
    let now = current_unix_ms();
    let src = story(now);
    let state = state(&src, None);
    state.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    let ev = state.rolling_arm_events_snapshot().await.into_iter().find(|e| e.operation.to_ascii_lowercase().ends_with("listkeys/action") && e.resource_id.contains("model")).unwrap();
    let known = state.seen_events.read().await.contains_key(&arm_event_hash(&ev));
    assert!(known, "the webhook asks this before it adds the act");
    state.run_fast_lane_with(src.as_ref(), now + 5 * MINUTE).await.unwrap();
    let r = state.investigation_report().await;
    assert_eq!(r.cases.iter().find(|c| c.resource_id.ends_with("/model")).unwrap().succeeded, 1);
}

#[tokio::test]
async fn use_of_a_key_by_a_stranger_is_told_once() {
    let now = current_unix_ms();
    let src = Arc::new(Azure::default());
    let state = state(&src, None);
    cycle(&state, src.as_ref(), now).await;
    let read = now + 5 * MINUTE;
    src.act(read, ADMIN, "192.0.2.50", LIST_AI, &ai(), "Succeeded", json!({}));
    src.set(&ai(), json!({"id": ai()}));
    src.used("192.0.2.200", now - 5 * DAY_MS, now, 100);
    src.used("203.0.113.99", read + MINUTE, read + 4 * MINUTE, 7);
    cycle(&state, src.as_ref(), read + 5 * MINUTE).await;
    let before = state.lane_metrics.read().await.operational_alerts_emitted;
    cycle(&state, src.as_ref(), read + 10 * MINUTE).await;
    cycle(&state, src.as_ref(), read + 90 * MINUTE).await;
    let r = state.investigation_report().await;
    let c = case(&r, Topic::SecretExposure);
    assert_eq!(c.verdict, Verdict::Suspected, "{c:#?}");
    let told = &state.investigation.lock().await.kept.told;
    assert_eq!(told.keys().filter(|k| k.starts_with("key_used_by_stranger|")).count(), 1);
    assert_eq!(state.lane_metrics.read().await.operational_alerts_emitted, before, "no second message");
}

#[tokio::test]
async fn records_of_a_case_come_from_azure_and_a_hole_is_named() {
    let now = current_unix_ms();
    let src = story(now);
    src.used(SUSPECT_IP, now - 40 * MINUTE, now - 5 * MINUTE, 30);
    let state = state(&src, None);
    cycle(&state, src.as_ref(), now).await;
    cycle(&state, src.as_ref(), now + MINUTE).await;
    let c = case(&state.investigation_report().await, Topic::SecretExposure);
    let r = state.read_case_records(src.as_ref(), &c.id).await.unwrap();
    let ids: BTreeSet<&str> = c.evidence.iter().map(|e| e.id.as_str()).collect();
    assert!(r.records.iter().all(|x| ids.contains(x.evidence_id.as_str())));
    let read = r.records.iter().find(|x| x.source == "activity_log").unwrap();
    assert_eq!((read.at_ms / 1_000, read.actor_name.as_str(), read.address.as_str(), read.count), ((now - 50 * MINUTE) / 1_000, SUSPECT.0, SUSPECT_IP, 1));
    let uses = r.records.iter().find(|x| x.source == "ai_requests").unwrap();
    assert_eq!((uses.count, r.per_day.iter().map(|d| d.count).sum::<u32>()), (30, 31));
    // The confirmation in Entra is not read again, so the answer may not claim to be whole.
    assert!(!r.complete && r.not_read_again.len() == 1);
    assert!(r.collections.iter().all(|c| c.complete && c.rows.is_some()));

    src.refuse("/providers/Microsoft.Insights", "http 429");
    let r = state.read_case_records(src.as_ref(), &c.id).await.unwrap();
    assert!(!r.complete && r.collections.iter().any(|c| !c.complete && c.why_not == "read_failed" && c.rows.is_none()));
    assert!(state.read_case_records(src.as_ref(), "no-such-case").await.is_none());
}

#[tokio::test]
async fn a_failed_risky_sign_in_makes_no_suspect() {
    let finding = |evidence: &str| MandatoryControlFinding {
        control_id: String::from("fdai.mon.ex-01"), priority: MandatoryPriority::High, severity: AttackPathSeverity::High, channel: MandatoryNotificationChannel::TeamsSms,
        direct_azure_alert_sms: false, status: MandatoryEvaluationStatus::Violated, actor: SUSPECT.0.to_string(), source_ip: SUSPECT_IP.to_string(),
        target_resource: String::from("entra:tenant"), subscription_id: String::new(), event_time_ms: 1, title_en: String::from("Risky sign-in (entra-risk-1-1)"), title_ko: String::new(),
        evidence: vec![evidence.to_string()], governance_proposal_hint: None,
    };
    assert!(identity_fact(&finding("risk_state=atRisk, outcome=failure")).is_none());
    assert_eq!(identity_fact(&finding("risk_state=atRisk, outcome=success")).unwrap().act, Act::IdentitySuspected);
    assert_eq!(identity_fact(&finding("risk_state=confirmedCompromised, outcome=failure")).unwrap().act, Act::IdentityCompromised);
    let mut refused = finding("outcome=success");
    refused.title_en = String::from("Many guesses (entra-spray-1)");
    assert!(identity_fact(&refused).is_none(), "a victim of guesses is no suspect");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn what_an_earlier_version_or_a_broken_write_left_is_no_obstacle() {
    with_test_database(|db| async move {
        let now = current_unix_ms();
        let src = story(now);
        let first = state(&src, Some(db.cfg.clone()));
        assert!(first.hydrate_from_persistence().await, "an empty database");
        cycle(&first, src.as_ref(), now).await;
        assert!(first.save_blob(persistence::INVESTIGATION_FACTS_BLOB_KEY, &json!({"store": {}, "a_field_of_a_later_version": 1}), now).await);
        assert!(first.save_blob(persistence::INVESTIGATION_CASES_BLOB_KEY, &json!([{"id": "half"}, 7]), now).await);
        let second = state(&src, Some(db.cfg.clone()));
        assert!(second.hydrate_from_persistence().await);
        assert!(second.investigation_report().await.cases.is_empty());
        assert!(second.investigation_report().await.incomplete, "nothing was judged yet");

        // A write that fails is no judgement that is lost: it is told, kept, and written later.
        db.query("ALTER TABLE mandatory_monitoring_state_blobs RENAME TO away").await;
        let ev = map_activity_rows_to_arm_events(&[json!({"TimeGenerated": format_iso_utc(now), "SubscriptionId": SUB, "Caller": SUSPECT.0, "CallerIpAddress": SUSPECT_IP,
            "OperationNameValue": LIST_AI, "ResourceId": ai(), "ActivityStatusValue": "Success"})], now);
        assert!(!second.investigate_events(&ev, &[], &[], now).await);
        let id = second.investigation_report().await.cases[0].id.clone();
        let entry = StepEntry { case_id: id, step: String::from("first_key_replaced"), owner: String::from("Key team"), ..StepEntry::default() };
        assert_eq!(second.enter_step(&entry, "x").await.unwrap_err().as_u16(), 503);
        assert!(second.investigation_report().await.cases[0].remediation.steps[0].entered.is_empty(), "not saved, so not shown");
        db.query("ALTER TABLE away RENAME TO mandatory_monitoring_state_blobs").await;
        assert!(second.investigate_events(&[], &[], &[], now + 1).await);
        let third = state(&src, Some(db.cfg.clone()));
        assert!(third.hydrate_from_persistence().await);
        assert_eq!(third.investigation_report().await.cases.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn what_people_enter_is_checked_and_never_proves_anything() {
    let now = current_unix_ms();
    let src = story(now);
    let state = state(&src, None);
    state.run_fast_lane_with(src.as_ref(), now).await.unwrap();
    let c = state.investigation_report().await.cases.into_iter().find(|c| c.resource_id.ends_with("/model")).unwrap();
    let entry = |owner: &str, done: bool| StepEntry { case_id: c.id.clone(), step: String::from("first_key_replaced"), owner: owner.to_string(), due_ms: None, reported_done: done };
    let status = |r: Result<StepNote, fdai_http_runtime::axum::http::StatusCode>| r.unwrap_err().as_u16();
    assert_eq!(status(state.enter_step(&StepEntry { step: String::from("no_such_step"), ..entry("a", false) }, "x").await), 404);
    assert_eq!(status(state.enter_step(&entry("line\nbreak", false), "x").await), 400);
    assert_eq!(status(state.enter_step(&entry(&"a".repeat(201), false), "x").await), 400);
    let first = state.enter_step(&entry("Key team", true), "one@contoso.example").await.unwrap();
    let again = state.enter_step(&entry("Other team", true), "two@contoso.example").await.unwrap();
    assert_eq!((again.reported_done_at_ms, again.reported_by.as_str()), (first.reported_done_at_ms, "one@contoso.example"));
    assert!(state.enter_step(&entry("", false), "x").await.unwrap().is_empty());
    assert!(state.investigation.lock().await.kept.notes.is_empty());
}

#[tokio::test]
async fn nobody_reads_or_changes_an_investigation_without_signing_in() {
    let src = Arc::new(Azure::default());
    let state = state(&src, None);
    let (st, none) = (|| State(state.clone()), HeaderMap::new);
    let answers = [
        handle_investigation(st(), none()).await,
        handle_records(st(), none(), Query::default()).await,
        handle_step(st(), none(), Json::default()).await,
        handle_reported(st(), none(), Json::default()).await,
    ];
    for a in answers {
        assert!(matches!(a.status().as_u16(), 401 | 403 | 503), "{}", a.status());
    }
    assert_eq!(src.times_asked(""), 0);
}

/// A scheduled report has no person. The token that both services of an installation share opens the
/// cases for it, and nothing else.
#[tokio::test]
async fn the_console_of_the_installation_reads_the_cases_for_a_schedule_and_nothing_more() {
    let state = state(&Arc::new(Azure::default()), None);
    let st = || State(state.clone());
    // Other tests of this binary set the same value.
    std::env::set_var("FDAI_OPERATOR_CONTROL_TOKEN", "llm-guard-test-tok");
    let sent = |pairs: &[(&'static str, &'static str)]| {
        pairs.iter().map(|(k, v)| (HeaderName::from_static(k), HeaderValue::from_static(v))).collect::<HeaderMap>()
    };
    let own = || sent(&[("x-fdai-operator-token", "llm-guard-test-tok"), ("x-fdai-purpose", "scheduled-report")]);
    assert_eq!(handle_investigation(st(), own()).await.status().as_u16(), 200);
    let refused = [
        handle_investigation(st(), sent(&[("x-fdai-operator-token", "llm-guard-wrong-to"), ("x-fdai-purpose", "scheduled-report")])).await,
        // A forwarder of the Console adds the token to every request that it passes on.
        handle_investigation(st(), sent(&[("x-fdai-operator-token", "llm-guard-test-tok")])).await,
        // A person is judged by the own sign-in, even when the Console adds its token.
        handle_investigation(st(), sent(&[("x-fdai-operator-token", "llm-guard-test-tok"), ("x-fdai-purpose", "scheduled-report"), ("authorization", "Bearer nobody")])).await,
        handle_records(st(), own(), Query::default()).await,
        handle_step(st(), own(), Json::default()).await,
        handle_reported(st(), own(), Json::default()).await,
    ];
    for a in refused {
        assert!(matches!(a.status().as_u16(), 401 | 403 | 503), "{}", a.status());
    }
}

#[tokio::test]
async fn what_a_suspect_read_inside_a_vault_is_a_case_and_the_work_of_others_is_not() {
    let now = current_unix_ms();
    let src = story(now);
    let vault = format!("/subscriptions/{SUB}/resourcegroups/rg-test/providers/microsoft.keyvault/vaults/safe");
    for (who, status, count) in [(SUSPECT, "200", 4), (SUSPECT, "403.0", 2), (ADMIN, "200", 9)] {
        src.vault.lock().unwrap().push(json!({"ResourceId": vault, "OperationName": "SecretGet", "Caller": who.0, "CallerOid": who.1, "CallerIp": SUSPECT_IP,
            "Status": status, "Requests": count, "FirstTime": format_iso_utc(now - 30 * MINUTE), "LastTime": format_iso_utc(now - 20 * MINUTE)}));
    }
    let state = state(&src, None);
    for n in 0..3 {
        cycle(&state, src.as_ref(), now + n * 15 * MINUTE).await;
    }
    let r = state.investigation_report().await;
    let found: Vec<&Case> = r.cases.iter().filter(|c| c.resource_id == vault).collect();
    assert_eq!(found.len(), 1, "{found:#?}");
    let c = found[0];
    assert_eq!((c.actor.id.as_str(), c.verdict, c.succeeded, c.refused), (SUSPECT.1, Verdict::ConfirmedBreach, 4, 2), "read three times, counted once");
    assert!(c.unknowns.iter().any(|u| u == "vault_rights_not_checked"));
    assert_eq!(c.remediation.state, RemediationState::Unknown, "Azure records no replacement of a vault secret here");
}

/// Azure answers `200` with an empty list when FDAI may not see the roles of a place.
#[tokio::test]
async fn roles_that_may_not_be_seen_are_never_reported_as_none() {
    let now = current_unix_ms();
    let src = story(now);
    for place in [ai(), disk(), format!("/subscriptions/{SUB}")] {
        src.set(&format!("{place}/providers/Microsoft.Authorization/roleAssignments"), json!({"value": []}));
        src.set(&format!("{place}/providers/Microsoft.Authorization/permissions"), json!({"value": []}));
    }
    let state = state(&src, None);
    for n in 0..2 {
        cycle(&state, src.as_ref(), now + n * 15 * MINUTE).await;
    }
    let r = state.investigation_report().await;
    assert_eq!(r.accounts[0].roles_left, None);
    assert!(r.accounts[0].not_known_because.iter().any(|w| w == "roles_read_refused"));
    let why = case(&r, Topic::SecretExposure).why_allowed.unwrap();
    assert_eq!(why.state, AccessState::Unknown);
    assert!(why.notes.iter().any(|n| n == "roles_not_readable_here"));
    assert_ne!(r.coverage.iter().find(|c| c.source == "roles").unwrap().state, Cover::Observed);
}

/// A missing right has to be given; a fault that passes needs nobody.
#[tokio::test]
async fn a_read_that_failed_is_not_called_a_missing_right() {
    let now = current_unix_ms();
    for (error, roles, directory) in [
        ("source_call_timeout", "roles_not_read_now", "directory_not_read_now"),
        ("http_503", "roles_not_read_now", "directory_not_read_now"),
        ("http_403 AuthorizationFailed", "roles_read_refused", "directory_read_refused"),
    ] {
        for part in ["/roleAssignments?", "/permissions?"] {
            let src = story(now);
            let answer = json!({"value": [{"actions": ["*/read"], "notActions": []}]});
            for place in [ai(), disk(), format!("/subscriptions/{SUB}")] {
                src.set(&format!("{place}/providers/Microsoft.Authorization/roleAssignments"), json!({"value": []}));
                src.set(&format!("{place}/providers/Microsoft.Authorization/permissions"), answer.clone());
            }
            src.refuse(part, error);
            src.graph.lock().unwrap().insert(format!("/v1.0/users/{}", SUSPECT.1), Err(String::from(error)));
            let state = state(&src, None);
            for n in 0..2 {
                cycle(&state, src.as_ref(), now + n * 15 * MINUTE).await;
            }
            let r = state.investigation_report().await;
            let said = &r.accounts[0].not_known_because;
            assert_eq!(r.accounts[0].roles_left, None);
            assert_eq!(said.iter().map(String::as_str).collect::<Vec<_>>(), [directory, roles], "{part} {error}");
            let blind = r.cases.iter().filter_map(|c| c.why_allowed.as_ref()).any(|w| w.notes.iter().any(|n| n == "roles_not_readable_here"));
            assert_eq!(blind, part == "/permissions?" && roles == "roles_read_refused", "{part} {error}");
        }
    }
}

/// Key Vault writes the short claim names for an app and the long ones for a person at the command line.
#[test]
fn both_ways_in_which_a_vault_names_a_caller_are_read() {
    for kql in [LA_VAULT_READS_KQL, super::super::collectors::LA_KEYVAULT_15M_KQL] {
        for name in ["Claim.oid", "claims/objectidentifier'", "Claim.upn", "claims/upn'", "'identity_claim_oid_g'", "identity_claims_objectidentifier_g'", "'identity_claim_upn_s'", "identity_claims_upn_s'"] {
            assert!(kql.contains(name), "{name}");
        }
    }
}

/// AI services name the caller only inside `properties_s`. Taking those calls for calls with a key
/// would confirm a breach that never happened.
#[test]
fn calls_with_an_identity_are_not_taken_for_calls_with_a_key() {
    assert!(LA_KEY_USE_KQL.contains("Who = parse_json(tostring(column_ifexists('properties_s', ''))).objectId"));
    assert!(LA_KEY_USE_KQL.contains("'identity', isnull(Who), 'other', 'key')"));
    assert!(super::super::collectors::LA_AOAI_15M_KQL.contains("properties_s', ''))).objectId)"));
}
