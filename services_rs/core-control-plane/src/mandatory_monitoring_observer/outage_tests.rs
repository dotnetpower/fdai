// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Nothing may be missed or alerted twice when Azure, Core, or the database was away for a while.
#![allow(clippy::expect_used)]

use fdai_http_runtime::pg_adapter::PgConnectionConfig;

use super::super::collectors::{map_activity_rows_to_arm_events, ACTIVITY_REQUEST_COLUMNS};
use super::super::source_windows::IngestionWindow;
use super::*;
use crate::test_database::{with_test_database, TestDatabase};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

fn row(name: &str, at_ms: i64) -> Value {
    let mut row = activity_row(&format_iso_utc(at_ms));
    row["ResourceId"] = json!(PIP.replace("pip-rogue", name));
    row["EventDataId"] = json!(format!("event-{name}"));
    row
}

pub(super) fn state_on(cfg: PgConnectionConfig, src: &Arc<MockSource>) -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new_with_persistence(
        super::cfg(MandatoryMonitoringPolicy::default()),
        MandatoryObserverPersistence::for_test(cfg),
    )
    .with_collection_config(MandatoryCollectionConfig {
        subscriptions: vec![String::from("sub-1")],
        workspace_ids: vec![String::from("ws-1")],
        ..MandatoryCollectionConfig::default()
    })
    .with_telemetry_source(src.clone())
}

/// Console records about one public IP address.
async fn records(db: &TestDatabase, name: &str) -> String {
    db.scalar(&format!(
        "SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'resource' LIKE '%{name}'"
    ))
    .await
}

async fn alerts(state: &MandatoryMonitoringObserverState) -> u64 {
    state.lane_metrics.read().await.operational_alerts_emitted
}

#[tokio::test]
async fn events_of_a_long_azure_outage_are_judged_when_it_ends() {
    let src = Arc::new(MockSource::default());
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    state.run_fast_lane_with(src.as_ref(), T0).await.expect("report");
    let before = state.source_positions.read().await.start("la_azure_activity_10m", "ws-1", T0, 0).since_ms;

    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Err(String::from("la_http_503")));
    src.set_arm("/subscriptions/", Err(String::from("arm_http_503")));
    for step in 1..=30 {
        let now = T0 + step * 10 * MINUTE;
        if let Some(r) = state.run_fast_lane_with(src.as_ref(), now).await {
            assert_ne!(r.control_statuses["fdai.mon.al-10"], MandatoryEvaluationStatus::Compliant);
        }
    }
    let back = T0 + 5 * HOUR + MINUTE;
    let resumed = state.source_positions.read().await.start("la_azure_activity_10m", "ws-1", back, 0).since_ms;
    assert_eq!(resumed, before, "a failed read must not move the position");

    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![row("pip-during", T0 + 2 * HOUR)]));
    let emitted = alerts(&state).await;
    let r = state.run_fast_lane_with(src.as_ref(), back).await.expect("report");
    assert_eq!(r.control_statuses["fdai.mon.al-10"], MandatoryEvaluationStatus::Violated);
    assert_eq!(alerts(&state).await, emitted + 1);
    // The overlap returns the same record again.
    state.run_fast_lane_with(src.as_ref(), back + 5 * MINUTE).await.expect("report");
    assert_eq!(alerts(&state).await, emitted + 1);
}

#[test]
fn a_record_that_reaches_the_workspace_late_is_inside_the_next_window() {
    let kql = IngestionWindow::open_ended(T0, T0 + HOUR).render(LA_AZURE_ACTIVITY_10M_KQL);
    assert!(kql.contains("ingestion_time()"), "a window over the event time would skip late records");
    assert!(ACTIVITY_REQUEST_COLUMNS.iter().all(|(column, _)| kql.contains(column)));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_restart_alerts_once_and_catches_up() {
    with_test_database(|db| async move {
        let now = current_unix_ms();
        let src = Arc::new(MockSource::default());
        src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![row("pip-before", now - 3 * HOUR)]));
        let first = state_on(db.cfg.clone(), &src);
        assert!(first.hydrate_from_persistence().await);
        first.run_fast_lane_with(src.as_ref(), now - 3 * HOUR + 5 * MINUTE).await.expect("report");
        assert_eq!(records(&db, "pip-before").await, "1");
        let read = first.source_positions.read().await.start("la_azure_activity_10m", "ws-1", now, 0).since_ms;
        drop(first);

        // Core was down for three hours; Azure returns the old record and one from meanwhile.
        src.set_la(
            LA_AZURE_ACTIVITY_10M_KQL,
            Ok(vec![row("pip-before", now - 3 * HOUR), row("pip-while-down", now - HOUR)]),
        );
        let second = state_on(db.cfg.clone(), &src);
        assert!(second.hydrate_from_persistence().await);
        let resumed = second.source_positions.read().await.start("la_azure_activity_10m", "ws-1", now, 0).since_ms;
        assert_eq!(resumed, read);
        second.run_fast_lane_with(src.as_ref(), now).await.expect("report");
        assert_eq!(alerts(&second).await, 1, "only the event of the downtime is new");
        assert_eq!(records(&db, "pip-while-down").await, "1");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_raised_without_a_database_reaches_the_console_later() {
    with_test_database(|db| async move {
        let now = current_unix_ms();
        let src = Arc::new(MockSource::default());
        let mut down = db.cfg.clone();
        down.port = 1;
        let mut state = state_on(down, &src);
        assert!(!state.hydrate_from_persistence().await, "the lanes must wait for the saved state");

        src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![row("pip-no-db", now - 5 * MINUTE)]));
        state.run_fast_lane_with(src.as_ref(), now).await.expect("report");
        assert_eq!(state.dispatch_log.lock().await.pending.len(), 1);
        assert_eq!(records(&db, "pip-no-db").await, "0");

        state.persistence = Arc::new(MandatoryObserverPersistence::for_test(db.cfg.clone()));
        state.run_fast_lane_with(src.as_ref(), now + 5 * MINUTE).await.expect("report");
        assert_eq!(records(&db, "pip-no-db").await, "1");
        assert!(state.dispatch_log.lock().await.pending.is_empty());
        assert_eq!(alerts(&state).await, 1);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_control_that_finds_a_told_act_later_completes_its_record() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        let address = PIP.replace("pip-rogue", "pip-joined");
        let finding = |control: &str, actor: &str, at: i64, evidence: &[&str]| -> MandatoryControlFinding {
            fdai_http_runtime::serde_json::from_value(json!({
                "control_id": control, "priority": "high", "severity": "critical", "channel": "teams_sms",
                "direct_azure_alert_sms": false, "status": "violated", "actor": actor, "source_ip": "", "target_resource": address,
                "subscription_id": "sub-1", "event_time_ms": at, "title_en": "New", "title_ko": "새 주소",
                "evidence": evidence, "governance_proposal_hint": null
            }))
            .expect("finding")
        };
        let now = current_unix_ms();
        state.enqueue_findings(&[finding("fdai.mon.pq-02", "unknown-caller", now, &["is_ci=false"])]).await;
        state.flush_pending_alerts().await;
        db.scalar("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%' RETURNING 'x'").await;
        state.enqueue_findings(&[finding("fdai.mon.al-10", "a@example.invalid", now - 5 * MINUTE, &["is_new=true"])]).await;
        state.flush_pending_alerts().await;

        assert_eq!(records(&db, "pip-joined").await, "1");
        assert_eq!(alerts(&state).await, 1);
        assert_eq!(
            db.scalar("SELECT value->>'state' || ' ' || (value->>'observation') FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await,
            "acknowledged 새 주소 [actor=a@example.invalid; is_ci=false; also_controls=al-10]"
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_checked_alert_opens_again_for_what_came_later() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        let now = current_unix_ms();
        let finding = |control: &str, target: &str, minute: i64, evidence: &[&str]| -> MandatoryControlFinding {
            fdai_http_runtime::serde_json::from_value(json!({
                "control_id": control, "priority": "high", "severity": "critical", "channel": "teams_sms",
                "direct_azure_alert_sms": false, "status": "violated", "actor": "reopen@example.invalid", "source_ip": "",
                "target_resource": target, "subscription_id": "sub-reopen", "event_time_ms": now + minute * MINUTE,
                "title_en": "T", "title_ko": "제목", "evidence": evidence, "governance_proposal_hint": null
            }))
            .expect("finding")
        };
        let raise = async |f: MandatoryControlFinding| {
            state.enqueue_findings(&[f]).await;
            state.flush_pending_alerts().await;
        };
        let decide = async |decision: &str| {
            db.scalar(&format!(
                "UPDATE state_kv SET value = value || '{{\"state\": \"acknowledged\", \"acknowledged_by\": \"op\", \"acknowledged_at\": \"2026-12-29T00:00:00Z\", \
                   \"disposition\": \"{decision}\"}}' WHERE key LIKE 'runtime:operational-alert:%' RETURNING 'x'"
            ))
            .await;
        };
        let seen = async || {
            db.scalar(
                "SELECT string_agg(concat_ws(' ', value->>'state', COALESCE(value->>'acknowledged_by', '-'), COALESCE(value->>'disposition', '-'), \
                   COALESCE(value#>>'{earlier_decision,by}', '-'), COALESCE(value#>>'{earlier_decision,decision}', '-')), ',') \
                 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'",
            )
            .await
        };
        let clear = async || {
            db.scalar("WITH gone AS (DELETE FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' RETURNING 1) SELECT count(*)::text FROM gone").await;
        };
        let group = |name: &str| format!("/subscriptions/sub-reopen/resourceGroups/{name}");

        // A deletion that goes on.
        raise(finding("fdai.mon.ex-12", &group("a"), 0, &["distinct_deletes_10m=24"])).await;
        decide("expected_work").await;
        raise(finding("fdai.mon.ex-12", &group("a"), 2, &["distinct_deletes_10m=30"])).await;
        assert_eq!(seen().await, "acknowledged op expected_work - -", "more of what the person saw");
        raise(finding("fdai.mon.ex-12", &group("b"), 4, &["distinct_deletes_10m=30"])).await;
        assert_eq!(seen().await, "open - - op expected_work");
        assert!(db.scalar("SELECT value->>'observation' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await.contains("다른 리소스 그룹에서도 삭제했습니다: b"));
        // The incident of a promoted alert goes on.
        decide("promoted").await;
        raise(finding("fdai.mon.ex-12", &group("c"), 6, &["distinct_deletes_10m=30"])).await;
        assert_eq!(seen().await, "open op promoted op promoted");
        clear().await;

        // The same act again on the same resource, only seconds later.
        let vault = format!("{}/providers/Microsoft.KeyVault/vaults/kv", group("a"));
        raise(finding("fdai.mon.al-25", &vault, 10, &["op=delete"])).await;
        decide("expected_work").await;
        raise(finding("fdai.mon.al-25", &vault, 11, &["op=delete"])).await;
        assert_eq!(seen().await, "open - - op expected_work");
        clear().await;

        // A state that lasts was accepted once.
        raise(finding("fdai.mon.ex-08", "app", 0, &["new_ip=true"])).await;
        decide("expected_work").await;
        raise(finding("fdai.mon.ex-08", "app", 25 * 60, &["new_ip=true"])).await;
        assert_eq!(seen().await, "acknowledged op expected_work - -");
    })
    .await;
}

fn arm(who: &str, operation: &str, name: &str, at: i64, operation_id: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: at,
        subscription_id: String::from("sub-1"),
        caller: who.to_string(),
        operation: operation.to_string(),
        resource_id: format!("/subscriptions/sub-1/resourceGroups/{name}"),
        status: String::from("Succeeded"),
        correlation_id: operation_id.to_string(),
        ..MandatoryArmEvent::default()
    }
}

/// Four groups that one person deletes in 13 minutes, with what an Azure service deletes along with them.
#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn four_groups_deleted_in_a_row_are_one_alert() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        let start = current_unix_ms() - 30 * MINUTE;
        let service = "00000000-0000-0000-0000-0000000000d1";
        let person = "groups@example.invalid";
        let delete = |who: &str, group: &str, n: i64, at: i64, id: &str| {
            arm(who, "Microsoft.Network/x/delete", &format!("{group}/providers/Microsoft.Network/x/{who}-{n}"), at, id)
        };
        let mut events = Vec::new();
        for (minute, group, count) in [(0, "a", 30), (5, "b", 164), (8, "c", 168), (13, "d", 23)] {
            let at = start + minute * MINUTE;
            let id = format!("op-{group}");
            events.extend((0..count).map(|n| delete(person, group, n, at + n, &id)));
            events.push(delete(service, group, 0, at + 500, &id));
            events.extend((1..25).map(|n| delete(service, group, n, at + 500 + n, &format!("own-{group}-{n}"))));
            let report = evaluate_mandatory_monitoring(
                &MandatoryMonitoringInput { arm_events: events.clone(), ..MandatoryMonitoringInput::default() },
                &MandatoryMonitoringPolicy::default(),
            );
            let found: Vec<_> = report.findings.into_iter().filter(|f| f.control_id == "fdai.mon.ex-12").collect();
            assert_eq!(found.len(), 1, "{group}: the service works for the person");
            state.enqueue_findings(&found).await;
            state.flush_pending_alerts().await;
        }
        assert_eq!(alerts(&state).await, 1);
        let one = "FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        assert_eq!(db.scalar(&format!("SELECT count(*)::text {one}")).await, "1");
        let text = db.scalar(&format!("SELECT value->>'observation' {one}")).await;
        for expected in ["다른 리소스 그룹에서도 삭제했습니다: b, c, d.", "모두 합하면 485개", &format!("also_deleted_by={service}"), "actor=groups@example.invalid"] {
            assert!(text.contains(expected), "{expected}: {text}");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_attack_chain_is_not_told_again_when_the_hour_moves_on() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone(), &Arc::new(MockSource::default()));
        let start = current_unix_ms() - 64 * MINUTE;
        let who = "chain@example.invalid";
        const GRANT: &str = "Microsoft.Authorization/roleAssignments/write";
        const WIPE: &str = "Microsoft.Insights/diagnosticSettings/delete";
        const KEYS: &str = "Microsoft.Storage/storageAccounts/listKeys/action";
        let observe = async |minute: i64, operation: &str| {
            let at = start + minute * MINUTE;
            state.push_rolling_arm_events(&[arm(who, operation, &format!("m{minute}"), at, "")], at, false).await;
            state.emit_attack_chains().await;
        };
        for (minute, operation) in [(0, GRANT), (3, WIPE), (6, KEYS), (20, GRANT)] {
            observe(minute, operation).await;
        }
        let seen = async || db.scalar("SELECT string_agg(concat_ws(' ', value->>'state', value->>'observation'), ',') FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await;
        let told = seen().await;
        assert!(told.starts_with("open ") && !told.contains(','), "{told}");
        db.scalar("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%' RETURNING 'x'").await;
        // Nothing new happened: the first step is only known by another read.
        state.emit_attack_chains().await;
        assert!(seen().await.starts_with("acknowledged "));
        // The first grant left the hour, and the person goes on after someone checked the alert.
        observe(62, KEYS).await;
        assert!(seen().await.starts_with("open "));
    })
    .await;
}

#[test]
fn every_source_keeps_the_operation_id_of_a_deletion_only() {
    for (operation, expected) in [("Microsoft.Network/networkInterfaces/delete", "op-1"), ("Microsoft.Network/networkInterfaces/write", "")] {
        let mut row = row("nic", T0);
        row["OperationNameValue"] = json!(operation);
        row["CorrelationId"] = json!("op-1");
        assert_eq!(map_activity_rows_to_arm_events(&[row], T0)[0].correlation_id, expected);
        let payload = json!({"schemaId": "azureMonitorCommonAlertSchema", "data": {"alertContext": {
            "operationName": operation, "status": "Succeeded", "caller": "a@example.invalid", "correlationId": "op-1", "resourceId": PIP}}});
        assert_eq!(parse_azure_common_alert_schema(&payload, T0).expect("event").correlation_id, expected);
    }
    assert!(LA_AZURE_ACTIVITY_10M_KQL.contains("CorrelationId"));
}

/// The Console shows the Defender plans from the database, also while Core or Azure is away.
#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_defender_plans_are_kept_for_the_console() {
    use super::super::collectors::ARG_DEFENDER_PRICINGS_KQL;
    use super::super::defender_plans::{ARG_DEFENDER_UNITS_KQL, PLANS_KEY};
    with_test_database(|db| async move {
        let src = Arc::new(MockSource::default());
        src.set_arg(ARG_DEFENDER_PRICINGS_KQL, Ok(vec![json!({"subscriptionId": "sub-1", "name": "KeyVaults", "tier": "Free", "trial": "P30D"})]));
        src.set_arg(ARG_DEFENDER_UNITS_KQL, Ok(vec![json!({"subscriptionId": "sub-1", "type": "microsoft.keyvault/vaults", "units": 4})]));
        let state = state_on(db.cfg.clone(), &src);
        state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
        let kept = || async { fdai_http_runtime::serde_json::from_str::<Value>(&db.scalar(&format!("SELECT value::text FROM state_kv WHERE key = '{PLANS_KEY}'")).await).expect("json") };
        let picture = kept().await;
        assert_eq!((&picture["read_at_ms"], &picture["plans"][0]["needed"]), (&json!(T0), &json!(true)));
        // No price list was read, so there is a count and no cost.
        assert_eq!(picture["plans"][0]["subscriptions"], json!([{"id": "sub-1", "on": false, "units": 4.0, "trial_days": 30}]));
        assert!(picture["prices_at_ms"].is_null() && picture["plans"][0]["unit_usd"].is_null());

        // An answer that fails leaves the earlier picture with its time.
        src.set_arg(ARG_DEFENDER_PRICINGS_KQL, Err(String::from("ARG HTTP 503")));
        state.run_baseline_lane_with(src.as_ref(), T0 + 15 * MINUTE).await;
        assert_eq!(kept().await, picture);

        // The price list is asked again when its first answer does not come in time.
        src.set_arg(ARG_DEFENDER_PRICINGS_KQL, Ok(vec![json!({"subscriptionId": "sub-1", "name": "KeyVaults", "tier": "Free"})]));
        let list = json!({"Items": [{"productName": "Microsoft Defender for Key Vault", "meterName": "Per node Std Node", "armRegionName": "Global", "currencyCode": "USD", "retailPrice": 0.5}]});
        *src.prices.lock().unwrap() = vec![Ok(list), Err(String::from("prices_timeout"))];
        let later = T0 + 30 * MINUTE;
        state.run_baseline_lane_with(src.as_ref(), later).await;
        let picture = kept().await;
        assert_eq!((&picture["prices_at_ms"], &picture["plans"][0]["subscriptions"][0]["usd"]), (&json!(later), &json!(1460.0)));
    })
    .await;
}
