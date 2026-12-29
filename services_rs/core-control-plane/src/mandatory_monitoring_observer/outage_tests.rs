//! Nothing may be missed or alerted twice when Azure, Core, or the database was away for a while.
#![allow(clippy::expect_used)]

use fdai_http_runtime::pg_adapter::PgConnectionConfig;

use super::super::collectors::ACTIVITY_REQUEST_COLUMNS;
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
