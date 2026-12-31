// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the observer stores in PostgreSQL, and which alerts it raises and ends.
#![allow(clippy::expect_used, clippy::panic)]

use super::metrics::{MetricsOutcome, MetricSampleItem};
use super::persistence::{persist_activity_outcome, persist_metrics_outcome};
use super::*;
use crate::azure_log_observer_telemetry::{persist_scoped_log_errors, persist_telemetry_series_point, ScopedLogErrors};
use crate::operational_alert_dispatcher::{dispatch_operational_alert, AlertSeverity, OperationalAlertEvent};
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    run_compaction_within, run_ontology_hot_cold_compaction, HotColdCompactionConfig,
};

const MIGRATION: &str = include_str!("../../../migrations/0013_azure_telemetry_series_point_key.sql");

async fn connect(db: &TestDatabase) -> PgWireClient {
    PgWireClient::connect(&db.cfg).await.expect("connection")
}

/// Title and state of every operational alert.
async fn alerts(db: &TestDatabase) -> Vec<String> {
    let rows = db
        .query(
            "SELECT (value->>'vector') || ': ' || COALESCE(value->>'state', 'open') FROM state_kv \
             WHERE key LIKE 'runtime:operational-alert:%' ORDER BY 1",
        )
        .await;
    rows.into_iter().map(|mut row| row.remove(0)).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_point_is_stored_once_with_its_newest_value() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        for with_key in [true, false] {
            if !with_key {
                // A new binary can run before the migration.
                db.query("DROP INDEX uq_azure_telemetry_series_point").await;
                db.query("TRUNCATE azure_telemetry_series").await;
            }
            for (value, digest) in [(1.0, None), (1.0, None), (7.5, None), (1.0, Some("a")), (1.0, Some("b")), (1.0, Some("a"))] {
                persist_telemetry_series_point(
                    &mut client, "scope-1", "scope-1/vm", "compute.vm", "requests", "2026-12-20T00:05:00Z", value, "ok", digest,
                )
                .await;
            }
            let stored = db
                .scalar(
                    "SELECT string_agg(COALESCE(change_digest, '-') || value, ' ' ORDER BY change_digest NULLS FIRST) \
                     FROM azure_telemetry_series",
                )
                .await;
            assert_eq!(stored, "-7.5 a1 b1", "with key: {with_key}");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_migration_removes_repeated_points_and_can_run_again() {
    with_test_database(|db| async move {
        db.query("DROP INDEX uq_azure_telemetry_series_point").await;
        db.query(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, metric_or_change_concept, \
               valid_at, value, change_digest, ingested_at) \
             SELECT 's', 'r', 't', 'requests', date_trunc('hour', NOW()) - INTERVAL '10 days' + step * INTERVAL '5 minutes', \
                    copy, digest, NOW() - INTERVAL '9 days' + copy * INTERVAL '1 minute' \
             FROM generate_series(0, 11) step, generate_series(1, 3) copy, (VALUES (NULL), ('d')) digests(digest)",
        )
        .await;
        for _ in 0..2 {
            db.query(MIGRATION).await;
            let kept = "SELECT count(*) || ' ' || min(value) || ' ' || max(value) FROM azure_telemetry_series";
            assert_eq!(db.scalar(kept).await, "24 3 3");
        }
        let unique = "SELECT indisunique::text FROM pg_index WHERE indexrelid = 'uq_azure_telemetry_series_point'::regclass";
        assert_eq!(db.scalar(unique).await, "true");
        // The hourly summary counts every point once.
        let receipt = run_ontology_hot_cold_compaction(&db.cfg, HotColdCompactionConfig::default()).await.expect("cleanup");
        assert_eq!((receipt.hot_rows_moved, receipt.failures.len(), receipt.more_due), (24, 0, false));
        assert_eq!(db.scalar("SELECT sum(sample_count)::text FROM azure_telemetry_rollup_hourly").await, "24");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_cleanup_works_through_a_backlog_of_every_subscription() {
    with_test_database(|db| async move {
        // Three subscriptions: 50,000 expired points each, more than two batches, and 100 current ones.
        db.query(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value) \
             SELECT 'sub-' || s, 'sub-' || s || '/r' || (n % 50), 't', 'requests', \
                    date_trunc('hour', NOW()) - INTERVAL '12 days' + (n / 50) * INTERVAL '1 minute', n \
             FROM generate_series(1, 3) s, generate_series(0, 49999) n",
        )
        .await;
        db.query(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value) \
             SELECT 'sub-' || s, 'sub-' || s || '/now', 't', 'requests', NOW() - n * INTERVAL '1 minute', n \
             FROM generate_series(1, 3) s, generate_series(1, 100) n",
        )
        .await;
        db.query(
            "INSERT INTO azure_telemetry_rollup_hourly (subscription_id, resource_id, resource_type, metric_or_change_concept, \
               bucket_hour, sample_count, min_val, max_val, avg_val, p95_val, sum_sq, latest_ingested_at) \
             SELECT 'sub-1', 'old', 't', 'requests', date_trunc('hour', NOW()) - INTERVAL '100 days' + n * INTERVAL '1 hour', \
                    1, 1, 1, 1, 1, 1, NOW() FROM generate_series(0, 71) n",
        )
        .await;

        // While another process holds the lock, a run leaves everything alone.
        let mut other = connect(&db).await;
        let key: i64 = fdai_http_runtime::pg_adapter::temporal_causal_pg::ONTOLOGY_COMPACTION_ADVISORY_LOCK;
        other.simple_query(&format!("SELECT pg_try_advisory_lock({key})")).await.expect("lock");
        let policy = HotColdCompactionConfig::default();
        assert!(run_ontology_hot_cold_compaction(&db.cfg, policy).await.expect("cleanup").skipped);
        other.simple_query("SELECT pg_advisory_unlock_all()").await.expect("unlock");

        // Without time, a run stops and says that work is left.
        let cut = run_compaction_within(&db.cfg, policy, std::time::Duration::ZERO).await.expect("cleanup");
        assert_eq!((cut.more_due, cut.hot_rows_moved), (true, 0));

        let receipt = run_ontology_hot_cold_compaction(&db.cfg, policy).await.expect("cleanup");
        assert_eq!((receipt.hot_rows_moved, receipt.more_due), (150_000, false));
        assert_eq!(receipt.failures, Vec::<String>::new());
        assert!(receipt.hot_to_warm_batches_run >= 9, "{receipt:?}");
        assert_eq!(db.scalar("SELECT count(*)::text FROM azure_telemetry_series").await, "300");
        // Every point is in exactly one hourly summary, and each summary holds the whole hour of a resource.
        let summary = "SELECT sum(sample_count) || ' ' || max(sample_count) FROM azure_telemetry_rollup_hourly WHERE resource_id <> 'old'";
        assert_eq!(db.scalar(summary).await, "150000 60");
        assert_eq!(db.scalar("SELECT count(*)::text FROM azure_telemetry_rollup_hourly WHERE resource_id = 'old'").await, "0");
        assert_eq!(db.scalar("SELECT sum(row_count)::text FROM ontology_cold_archive_manifest").await, "72");

        // Above the row limit, only the newest rows stay.
        db.query(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value) \
             SELECT 'sub-2', 'busy', 't', 'requests', NOW() - n * INTERVAL '1 minute', n FROM generate_series(1, 3000) n",
        )
        .await;
        let small = HotColdCompactionConfig { max_hot_rows_per_scope: 1_000, ..policy };
        run_ontology_hot_cold_compaction(&db.cfg, small).await.expect("cleanup");
        let left: i64 = db
            .scalar("SELECT count(*)::text FROM azure_telemetry_series WHERE subscription_id = 'sub-2'")
            .await
            .parse()
            .expect("count");
        assert!((1_000..=1_200).contains(&left), "{left}");
        assert_eq!(db.scalar("SELECT count(*)::text FROM azure_telemetry_series WHERE subscription_id = 'sub-1'").await, "100");
    })
    .await;
}

fn sample(resource: &str, metric: &str, value: f64) -> MetricSampleItem {
    let time = format_utc_rfc3339_now();
    MetricSampleItem {
        resource_id: resource.to_string(),
        resource_name: String::from("web"),
        resource_type: String::from("compute.web-app"),
        metric_name: metric.to_string(),
        unit: String::from("Count"),
        latest_value: Some(value),
        latest_timestamp: time.clone(),
        points: 1,
        series_points: vec![(time, value)],
    }
}

/// The same sample from a time bucket that is over.
fn finished(mut item: MetricSampleItem) -> MetricSampleItem {
    let time = String::from("2026-12-26T00:00:00Z");
    item.series_points = vec![(time.clone(), item.latest_value.unwrap_or_default())];
    item.latest_timestamp = time;
    item
}

async fn observe(client: &mut PgWireClient, samples: Vec<MetricSampleItem>) {
    let outcome = MetricsOutcome {
        subscription_id: String::from("s"),
        status: String::from("ready"),
        coverage: String::from("complete"),
        freshness: String::from("fresh"),
        duration_ms: 1,
        error: None,
        targets_probed: 1,
        targets_succeeded: 1,
        points_collected: samples.len(),
        samples,
    };
    persist_metrics_outcome(client, &outcome, &format_utc_rfc3339_now()).await.expect("stored");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_metric_of_a_resource_has_its_own_alert() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        let web = "scope-1/rg/alert-per-metric";
        // An older version raised one alert for the resource, named after the metric that came first.
        let old = OperationalAlertEvent {
            source: String::from("azure_log_observer"),
            alert_kind: String::from("metric_stress_critical"),
            severity: AlertSeverity::High,
            subscription_id: String::from("scope-1"),
            resource_id: web.to_string(),
            title: String::from("Critical Azure Monitor stress on Http5xx"),
            summary: String::from("s"),
            recommended_guard: None,
            evidence_digest: String::from("d"),
            observed_at: format_utc_rfc3339_now(),
        };
        dispatch_operational_alert(Some(&mut client), old).await;
        observe(&mut client, vec![sample(web, "CpuPercentage", 20.0)]).await;
        assert_eq!(alerts(&db).await, ["Critical Azure Monitor stress on Http5xx: open"], "another metric ends nothing");

        observe(&mut client, vec![sample(web, "Http5xx", 400.0), sample(web, "CpuPercentage", 99.0)]).await;
        let (cpu, errors) = ("Critical Azure Monitor stress on CpuPercentage", "Critical Azure Monitor stress on Http5xx");
        assert_eq!(
            alerts(&db).await,
            [format!("{cpu}: open"), format!("{errors}: open"), format!("{errors}: resolved")],
            "the new alert replaces the old one"
        );
        // The processor recovers while the errors go on.
        observe(&mut client, vec![sample(web, "Http5xx", 400.0), sample(web, "CpuPercentage", 20.0)]).await;
        let half = [format!("{cpu}: resolved"), format!("{errors}: open"), format!("{errors}: resolved")];
        assert_eq!(alerts(&db).await, half);
        // The errors of the last seconds are few because their five minutes are not over.
        observe(&mut client, vec![sample(web, "Http5xx", 0.0)]).await;
        assert_eq!(alerts(&db).await, half);
        observe(&mut client, vec![finished(sample(web, "Http5xx", 0.0))]).await;
        assert_eq!(alerts(&db).await[1], format!("{errors}: resolved"));
        // It can come back at once.
        observe(&mut client, vec![sample(web, "Http5xx", 500.0)]).await;
        assert!(alerts(&db).await.contains(&format!("{errors}: open")));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_alert_from_before_a_restart_ends_too() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        let web = "scope-1/rg/alert-before-restart";
        let id = crate::operational_alert_dispatcher::conditional_alert_id(
            "azure_log_observer", "metric_stress_critical", web, "CpuPercentage",
        );
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES ('runtime:operational-alert:{id}', \
               '{{\"alert_id\": \"{id}\", \"vector\": \"cpu\", \"state\": \"acknowledged\"}}')"
        ))
        .await;
        observe(&mut client, vec![sample(web, "CpuPercentage", 20.0)]).await;
        assert_eq!(alerts(&db).await, ["cpu: resolved"]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_completed_changes_become_a_series() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        let event = |id: &str, category: &str, operation: &str, status: &str| {
            json!({
                "eventDataId": id, "category": { "value": category }, "operationName": { "value": operation },
                "status": { "value": status }, "eventTimestamp": "2026-12-26T00:01:00Z",
                "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm"
            })
        };
        let events = parse_activity_log_events(
            &json!({ "value": [
                event("e1", "Administrative", "Microsoft.Compute/virtualMachines/write", "Succeeded"),
                event("e2", "Administrative", "Microsoft.Compute/virtualMachines/write", "Started"),
                event("e3", "Administrative", "Microsoft.Compute/virtualMachines/delete", "Failed"),
                event("e4", "Administrative", "Microsoft.Storage/storageAccounts/listKeys/action", "Succeeded"),
                event("e5", "ResourceHealth", "Microsoft.Resourcehealth/healthevent/Updated/action", "Succeeded"),
                event("e6", "Policy", "Microsoft.Authorization/policies/audit/action", "Succeeded"),
                event("e7", "Administrative", "Microsoft.Compute/virtualMachines/restart/action", "Succeeded"),
            ] }),
            "s",
            false,
        );
        let outcome = ActivityLogOutcome {
            subscription_id: String::from("s"),
            status: String::from("ready"),
            coverage: String::from("complete"),
            freshness: String::from("fresh"),
            duration_ms: 1,
            events,
            error: None,
            windows: Default::default(),
        };
        persist_activity_outcome(&mut client, &outcome, &Default::default(), Duration::ZERO, &format_utc_rfc3339_now()).await.expect("stored");
        let concepts = "SELECT string_agg(metric_or_change_concept, ' ' ORDER BY metric_or_change_concept) FROM azure_telemetry_series";
        assert_eq!(
            db.scalar(concepts).await,
            "activity_microsoft.compute_virtualmachines_restart_action activity_microsoft.compute_virtualmachines_write"
        );
        // The journal has every event but the start of an operation whose result it has.
        let journal = "SELECT string_agg(properties->>'event_id', ' ' ORDER BY properties->>'event_id') FROM inventory_observation_journal";
        assert_eq!(db.scalar(journal).await, "e1 e3 e4 e5 e6 e7");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn many_events_hide_no_threat_and_lose_no_change() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        let limit = crate::azure_log_observer_telemetry::MAX_ACTIVITY_EVENTS_PERSISTED_PER_CYCLE;
        let event = |id: String, operation: &str| ActivityLogEventItem {
            correlation_id: id.clone(),
            event_id: id,
            operation: operation.to_string(),
            operation_status: String::from("Succeeded"),
            judged_by_control: false,
            category: String::from("Administrative"),
            resource_id: String::from("scope-s/rg/many"),
            resource_type: String::from("microsoft.test/things"),
            scope_ref: String::from("scope-s"),
            timestamp: String::from("2026-12-26T00:01:00Z"),
            level: String::from("Informational"),
            caller: String::from("a@example.com"),
            install: None,
            protection: None,
            setup: None,
            caller_name: String::new(),
            caller_ip: String::new(),
            user_agent: String::new(),
        };
        let mut events: Vec<_> = (0..limit + 50).map(|n| event(format!("many-{n}"), "Microsoft.Test/things/write")).collect();
        assert!(events[0].threat_hits().is_empty());
        events.push(event(String::from("many-threat"), "Microsoft.Authorization/roleAssignments/write"));
        assert!(!events[limit + 50].threat_hits().is_empty());
        let outcome = ActivityLogOutcome {
            subscription_id: String::from("s"),
            status: String::from("ready"),
            coverage: String::from("complete"),
            freshness: String::from("fresh"),
            duration_ms: 1,
            events,
            error: None,
            windows: Default::default(),
        };
        let threats_now = activity_alerts::plan(&outcome, &ActiveMutes::default()).threats;
        let count = |table: &str| format!("SELECT count(*)::text FROM {table}");
        let threats = "SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:threat-event:observer:%'";
        for stored in [limit + 1, limit + 51, limit + 51] {
            persist_activity_outcome(&mut client, &outcome, &threats_now, Duration::ZERO, &format_utc_rfc3339_now()).await.expect("stored");
            assert_eq!(db.scalar(threats).await, "1");
            assert_eq!(db.scalar(&count("inventory_observation_journal")).await, stored.to_string());
            assert_eq!(db.scalar(&count("azure_telemetry_series")).await, stored.to_string());
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_log_error_burst_ends_when_the_errors_stop() {
    with_test_database(|db| async move {
        let mut client = connect(&db).await;
        let read = |counts: &[(&str, &str, u64, u64)], complete: &[&str]| {
            let mut read = ScopedLogErrors {
                complete: complete.iter().map(|name| name.to_string()).collect(),
                incomplete: 2 - complete.len(),
                ..ScopedLogErrors::default()
            };
            for (resource, table, total, errors) in counts {
                let workspace = if resource.ends_with('b') { "ws-b" } else { "ws-a" };
                read.add("scope-1".into(), format!("scope-1/burst/{resource}"), table.to_string(), *total, *errors, workspace);
            }
            read
        };
        // An alert of an older version, which does not name the table.
        db.query(
            "INSERT INTO state_kv (key, value) VALUES ('runtime:operational-alert:0123456789abcdef', \
               '{\"alert_id\": \"0123456789abcdef\", \"vector\": \"old\", \"state\": \"open\", \
                 \"surface\": \"azure_log_observer\", \"category\": \"log_error_burst\", \
                 \"evidence_digest\": \"logburst:AppTraces:9\"}')",
        )
        .await;
        let both = ["ws-a", "ws-b"];
        let slot = |minute: u32| format!("2026-12-26T00:{minute:02}:00Z");
        let mut store = async |counts: &[(&str, &str, u64, u64)], complete: &[&str], minute: u32| {
            persist_scoped_log_errors(&mut client, &read(counts, complete), &slot(minute), &format_utc_rfc3339_now()).await
        };
        let raised = store(&[("a", "AppTraces", 100, 40), ("a", "AppRequests", 50, 50), ("b", "Syslog", 100, 30)], &["ws-a"], 0).await;
        let told: Vec<_> = raised.iter().map(|found| (found.resource_id.as_str(), found.symptom, found.detail.as_str())).collect();
        assert_eq!(
            told,
            [
                ("scope-1/burst/a", "log_error_burst", "50 of 50 records in AppRequests are errors; 40 of 100 records in AppTraces are errors"),
                ("scope-1/burst/b", "log_error_burst", "30 of 100 records in Syslog are errors"),
            ]
        );
        let (traces, requests, syslog) =
            ("Log error burst on AppTraces (40/100)", "Log error burst on AppRequests (50/50)", "Log error burst on Syslog (30/100)");
        let state = |requests_state: &str, syslog_state: &str, traces_state: &str, old: &str| {
            [
                format!("{requests}: {requests_state}"), format!("{traces}: {traces_state}"),
                format!("{syslog}: {syslog_state}"), format!("old: {old}"),
            ]
        };
        assert_eq!(alerts(&db).await, state("open", "open", "open", "open"));

        // One table recovers, one is close to the limit, and the workspace of b was not read.
        // The agents hear only of what is also worth an alert: four errors are not many.
        let quiet = store(&[("a", "AppTraces", 100, 12), ("a", "AppRequests", 50, 0), ("c", "Few", 4, 4)], &["ws-a"], 5).await;
        assert!(quiet.is_empty(), "{quiet:?}");
        assert_eq!(alerts(&db).await, state("resolved", "open", "open", "open"));
        // Nothing logs any more.
        store(&[], &both, 10).await;
        assert_eq!(alerts(&db).await, state("resolved", "resolved", "resolved", "resolved"));

        // The rate returns to zero instead of staying at its last value, and one slot is one point.
        store(&[("a", "AppTraces", 100, 0)], &both, 10).await;
        store(&[("a", "AppTraces", 200, 10)], &both, 10).await;
        let rates = "SELECT string_agg(value::text, ' ' ORDER BY valid_at) FROM azure_telemetry_series \
                     WHERE metric_or_change_concept = 'resource_log_error_rate_apprequests'";
        assert_eq!(db.scalar(rates).await, "1 0");
        assert_eq!(db.scalar(&rates.replace("apprequests", "apptraces")).await, "0.4 0.12 0.05");
        // A recurrence raises the alert again.
        store(&[("a", "AppTraces", 100, 40)], &both, 15).await;
        assert!(alerts(&db).await.contains(&format!("{traces}: open")));

        // Its workspace cannot be read, then nobody can tell which ones exist, and then it is gone.
        for (approved, open) in [(Some("ws-a"), true), (None, true), (Some("ws-b"), false)] {
            let read = ScopedLogErrors {
                incomplete: 1,
                approved: approved.map(|name| [name.to_string()].into()),
                ..ScopedLogErrors::default()
            };
            persist_scoped_log_errors(&mut client, &read, &slot(20), &format_utc_rfc3339_now()).await;
            assert_eq!(alerts(&db).await.contains(&format!("{traces}: open")), open, "{approved:?}");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_activity_log_only_suggests_who_made_a_change_that_azure_left_open() {
    const APP: &str = "00000000-0000-0000-0000-0000000000a1";
    const IDENTITY: &str = "00000000-0000-0000-0000-0000000000b2";
    with_test_database(|db| async move {
        let root = crate::catalog_materializer::resolve_repo_root();
        crate::catalog_sync::synchronize(&root, &db.cfg, false).await.expect("catalog");
        let mut client = connect(&db).await;
        let scope = parse_activity_log_events(&json!({"value": [{"eventDataId": "x"}]}), "sub-1", false)[0].scope_ref.clone();
        let target = |name: &str| format!("{scope}/resource-group/rg/providers/microsoft.compute/disks/{name}");
        db.query(&format!(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('id-1', 'Resource', \
             '{{\"type\": \"managed-identity\", \"name\": \"id-core\", \"properties\": {{\"properties\": {{\"principalId\": \"{IDENTITY}\"}}}}}}')"
        ))
        .await;
        for (name, actor, kind) in [
            ("one", "System", "arm.resourcechange.update"),
            ("two", "Unspecified", "arm.resourcechange.update"),
            ("app", "unknown", "arm.resourcechange.delete"),
            ("known", "first@example.com", "arm.resourcechange.update"),
            ("identity", IDENTITY, "arm.resourcechange.update"),
            ("late", "System", "arm.resourcechange.update"),
            ("failed", "System", "arm.resourcechange.update"),
            ("read", "System", "arm.resourcechange.update"),
            ("strange", "System", "arm.resourcechange.update"),
        ] {
            let node = json!({"target_ref": target(name), "change_kind": kind, "actor_ref": actor,
                "occurred_at": "2026-12-28T10:00:00.5Z"});
            db.query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{name}', 'Change', '{node}')"
            ))
            .await;
        }
        let event = |name: &str, caller: &str, time: &str, operation: &str, status: &str| {
            json!({"eventDataId": format!("ev-{name}"), "caller": caller, "eventTimestamp": format!("2026-12-28T{time}Z"),
                "operationName": {"value": format!("Microsoft.Compute/disks/{operation}")}, "status": {"value": status},
                "category": {"value": "Administrative"},
                "claims": if name == "app" { json!({"xms_mirid": "/subscriptions/s/resourcegroups/rg/providers/p/id-deploy"}) } else { json!({}) },
                "resourceId": format!("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/disks/{name}")})
        };
        let events = parse_activity_log_events(
            &json!({"value": [
                event("one", "a@example.com", "09:58:00", "write", "Started"),
                event("one", "A@example.com", "10:00:30", "write", "Succeeded"),
                event("two", "a@example.com", "09:58:00", "write", "Succeeded"),
                event("two", "b@example.com", "09:59:00", "write", "Succeeded"),
                event("app", APP, "09:59:00", "delete", "Accepted"),
                event("known", "b@example.com", "09:59:00", "write", "Succeeded"),
                event("late", "a@example.com", "09:30:00", "write", "Succeeded"),
                event("failed", "a@example.com", "09:59:00", "write", "Failed"),
                event("read", "a@example.com", "09:59:00", "read", "Succeeded"),
                event("strange", "a'; --@example.com", "09:59:00", "write", "Succeeded"),
            ]}),
            "sub-1",
            false,
        );
        // The same events come again in every cycle.
        for _ in 0..2 {
            super::change_actors::name_change_actors(&mut client, &events).await.expect("named");
        }
        let actors = db
            .query(
                "SELECT concat_ws(' ', id, properties->>'actor_ref', properties->>'actor_name', '|', properties->>'probable_actor_ref', \
                    properties->>'probable_actor_name', properties->>'probable_actor_at', properties->>'probable_actor_evidence_ref') \
                 FROM ontology_resource WHERE object_type = 'Change' ORDER BY id COLLATE \"C\"",
            )
            .await;
        let actors: Vec<String> = actors.into_iter().map(|mut row| row.remove(0)).collect();
        assert_eq!(
            actors,
            [
                format!("app unknown | {APP} id-deploy 2026-12-28T09:59:00Z azure-activity-log:ev-app"),
                String::from("failed System |"),
                format!("identity {IDENTITY} id-core |"),
                String::from("known first@example.com |"),
                String::from("late System |"),
                String::from("one System | A@example.com 2026-12-28T10:00:30Z azure-activity-log:ev-one"),
                String::from("read System |"),
                String::from("strange System |"),
                String::from("two Unspecified |"),
            ]
        );
    })
    .await;
}
