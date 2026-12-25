//! PostgreSQL integration tests for the Service Health report signal writer (issue 3003).
//!
//! Each test creates its own temporary database, creates the shipped `report_signal` table, writes
//! as the least-privilege `fdai_core` role, and drops the database even when it fails.
#![allow(clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};

use super::*;

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";
const ROLE_MIGRATION: &str = include_str!(
    "../../../migrations/services/0003_branches__core-control-plane__versions__20260809_core_runtime_role.sql"
);
const TABLE_MIGRATION: &str =
    include_str!("../../../migrations/alembic/0019_20260716_0018_llm_invocation.sql");

async fn try_query(cfg: &PgConnectionConfig, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let mut client = PgWireClient::connect(cfg).await?;
    let result = client.simple_query(sql).await;
    let _ = client.terminate().await;
    Ok(result?
        .rows
        .into_iter()
        .map(|row| row.into_iter().map(|v| v.unwrap_or_default()).collect())
        .collect())
}

async fn query(cfg: &PgConnectionConfig, sql: &str) -> Vec<Vec<String>> {
    try_query(cfg, sql)
        .await
        .unwrap_or_else(|e| panic!("query failed: {e}\nSQL: {sql}"))
}

fn between<'a>(sql: &'a str, start: &str, end: &str) -> &'a str {
    let from = sql.find(start).expect("block start");
    let length = sql[from..].find(end).expect("block end");
    &sql[from..from + length + end.len()]
}

#[derive(Clone)]
struct TempDb {
    admin: PgConnectionConfig,
    runtime: PgConnectionConfig,
}

impl TempDb {
    async fn apply_schema(&self) {
        let role = between(ROLE_MIGRATION, "DO $role$", "$role$;");
        // Roles are cluster-wide, so a parallel test may win the creation race.
        if let Err(error) = try_query(&self.admin, role).await {
            let found = query(&self.admin, "SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core';").await;
            assert!(!found.is_empty(), "could not create role fdai_core: {error}");
        }
        let table = between(TABLE_MIGRATION, "CREATE TABLE IF NOT EXISTS report_signal", ");");
        query(&self.admin, table).await;
        query(
            &self.admin,
            "GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE report_signal TO fdai_core;",
        )
        .await;
    }
}

async fn with_temp_database<F, Fut>(body: F)
where
    F: FnOnce(TempDb) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    let dsn = std::env::var(DSN_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{DSN_ENV} is not set: these tests need a disposable PostgreSQL server")
        });
    let server = PgConnectionConfig::from_dsn(&dsn)
        .unwrap_or_else(|e| panic!("{DSN_ENV} is not a valid PostgreSQL DSN: {e}"));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let name = format!(
        "fdai_shs_test_{}_{nanos}_{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    query(&server, &format!("CREATE DATABASE {name} TEMPLATE template0;")).await;

    let mut admin = server.clone();
    admin.database = name.clone();
    let mut runtime = admin.clone();
    runtime.options = Some(String::from("-c role=fdai_core"));
    let outcome = tokio::spawn(body(TempDb { admin, runtime })).await;

    query(&server, &format!("DROP DATABASE {name} WITH (FORCE);")).await;
    if let Err(failure) = outcome {
        std::panic::resume_unwind(failure.into_panic());
    }
}

fn every_signal_shape() -> Vec<ServiceHealthRead> {
    let mut events = Vec::new();
    for (index, event_type) in [
        "ServiceIssue",
        "PlannedMaintenance",
        "HealthAdvisory",
        "SecurityAdvisory",
    ]
    .into_iter()
    .enumerate()
    {
        for level in ["Critical", "Error", "Warning", "Informational"] {
            events.push(ObservedServiceHealthEvent {
                tracking_id: format!("T{index}-{level}"),
                event_type: event_type.to_string(),
                status: EventStatus::Active,
                title: String::from("Example's \\ title; $$ DROP"),
                event_level: Some(level.to_string()),
                impact_start_time: None,
                last_update_time: None,
            });
        }
    }
    let read = |subscription: &str, events, gap| ServiceHealthRead {
        subscription_id: subscription.to_string(),
        events,
        gap,
        unparsed_events: 0,
    };
    vec![
        read("example-subscription-a", events, None),
        read("example-subscription-b", Vec::new(), Some("read_failed")),
    ]
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_produced_row_is_accepted_once_per_day() {
    with_temp_database(|db| async move {
        db.apply_schema().await;
        let mut client = PgWireClient::connect(&db.runtime).await.expect("connect");
        let count = "SELECT count(*) FROM report_signal;";
        for (at, expected) in [
            ("2026-12-25T10:00:00Z", "17"),
            ("2026-12-25T11:00:00Z", "17"),
            ("2026-12-26T00:00:00Z", "34"),
        ] {
            for read in every_signal_shape() {
                record_service_health_signals(&mut client, &read, at)
                    .await
                    .expect("write signals");
            }
            assert_eq!(query(&db.runtime, count).await, [[expected]], "{at}");
        }
        let _ = client.terminate().await;
        assert_eq!(
            query(
                &db.runtime,
                "SELECT DISTINCT kind, title FROM report_signal \
                 WHERE category = 'security';"
            )
            .await,
            [[
                "service_health",
                "[Azure Service Health] security_advisory: Example's \\ title; $$ DROP"
            ]]
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_refused_write_reports_only_the_sqlstate_and_keeps_the_connection_usable() {
    with_temp_database(|db| async move {
        db.apply_schema().await;
        query(&db.admin, "REVOKE INSERT ON TABLE report_signal FROM fdai_core;").await;
        let mut client = PgWireClient::connect(&db.runtime).await.expect("connect");
        let read = every_signal_shape().remove(0);
        let failed = record_service_health_signals(&mut client, &read, "2026-12-25T10:00:00Z").await;
        assert_eq!(
            failed,
            Err(String::from("report_signal_write_failed:sqlstate_42501"))
        );
        client.simple_query("SELECT 1").await.expect("connection still usable");
        let _ = client.terminate().await;
    })
    .await;
}
