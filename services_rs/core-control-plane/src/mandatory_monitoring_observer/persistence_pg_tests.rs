//! PostgreSQL integration tests for the mandatory observer state store (issue 3369).
//!
//! Each test creates its own temporary database, applies the shipped migration SQL, runs the
//! store as the least-privilege `fdai_core` role, and drops the database even when it fails.
#![allow(clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};

use super::*;

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";
const ROLE_MIGRATION: &str = include_str!(
    "../../../../migrations/services/0003_branches__core-control-plane__versions__20260809_core_runtime_role.sql"
);
const STATE_MIGRATION: &str = include_str!(
    "../../../../migrations/services/0168_branches__core-control-plane__versions__20261224_core_mandatory_monitoring_state.sql"
);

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

/// Runs only the `CREATE ROLE fdai_core` block of the role migration; its table grants need
/// tables that a temporary database does not have.
async fn ensure_runtime_role(admin: &PgConnectionConfig) {
    let start = ROLE_MIGRATION.find("DO $role$").expect("role block start");
    let end = ROLE_MIGRATION[start..]
        .find("$role$;")
        .expect("role block end");
    let block = &ROLE_MIGRATION[start..start + end + "$role$;".len()];
    // Roles are cluster-wide, so a parallel test may win the creation race.
    if let Err(error) = try_query(admin, block).await {
        let found = query(admin, "SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core';").await;
        assert!(
            !found.is_empty(),
            "could not create role fdai_core: {error}"
        );
    }
}

#[derive(Clone)]
struct TempDb {
    admin: PgConnectionConfig,
    runtime: PgConnectionConfig,
}

impl TempDb {
    async fn apply_migration(&self) {
        ensure_runtime_role(&self.admin).await;
        query(&self.admin, STATE_MIGRATION).await;
    }

    fn store(&self) -> MandatoryObserverPersistence {
        MandatoryObserverPersistence {
            pg_config: Some(self.runtime.clone()),
            ..MandatoryObserverPersistence::default()
        }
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
        "fdai_mm_test_{}_{nanos}_{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    query(
        &server,
        &format!("CREATE DATABASE {name} TEMPLATE template0;"),
    )
    .await;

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

async fn save(store: &MandatoryObserverPersistence, key: &str, blob: Value, expires: Option<i64>) {
    let saved = store.persist_state_blob(key, &blob, 1_000, expires).await;
    assert_eq!(saved, Ok(true), "key {key}");
}

async fn read(
    store: &MandatoryObserverPersistence,
    key: &str,
    prefix: bool,
) -> Vec<(String, Value)> {
    let mut rows = store
        .load_state_blobs(key, prefix, 1_000)
        .await
        .expect("load state blobs");
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn keys(rows: &[(String, Value)]) -> Vec<&str> {
    rows.iter().map(|(key, _)| key.as_str()).collect()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn state_blobs_read_exact_and_prefix_overwrite_and_expire() {
    with_temp_database(|db| async move {
        db.apply_migration().await;
        assert_eq!(
            query(&db.runtime, "SELECT current_user;").await,
            [["fdai_core"]]
        );
        let store = db.store();

        save(&store, ARM_RING_BLOB_KEY, json!({"v": 1}), Some(9_000)).await;
        save(&store, "arm_ring_tail", json!({"v": 2}), None).await;
        save(&store, "kudu_known:app-a", json!(["a.zip"]), None).await;
        save(&store, "kudu_known:app-b", json!(["b.zip"]), None).await;

        assert_eq!(
            read(&store, ARM_RING_BLOB_KEY, false).await,
            [(String::from("arm_ring"), json!({"v": 1}))]
        );
        assert!(read(&store, "arm", false).await.is_empty());
        assert_eq!(
            keys(&read(&store, KUDU_KNOWN_BLOB_PREFIX, true).await),
            ["kudu_known:app-a", "kudu_known:app-b"]
        );

        let replaced = store
            .persist_state_blob(ARM_RING_BLOB_KEY, &json!({"v": 3}), 2_000, None)
            .await;
        assert_eq!(replaced, Ok(true));
        assert_eq!(
            read(&store, ARM_RING_BLOB_KEY, false).await,
            [(String::from("arm_ring"), json!({"v": 3}))]
        );
        assert_eq!(
            query(
                &db.admin,
                "SELECT updated_at_ms::text, coalesce(expires_at_ms::text, 'null') \
                 FROM mandatory_monitoring_state_blobs WHERE blob_key = 'arm_ring';",
            )
            .await,
            [["2000", "null"]]
        );

        save(&store, "exp:past", json!(1), Some(999)).await;
        save(&store, "exp:now", json!(2), Some(1_000)).await;
        save(&store, "exp:future", json!(3), Some(1_001)).await;
        save(&store, "exp:never", json!(4), None).await;
        assert_eq!(
            keys(&read(&store, "exp:", true).await),
            ["exp:future", "exp:never"]
        );
        assert!(read(&store, "exp:past", false).await.is_empty());
        save(&store, "exp:past", json!(5), None).await;
        assert_eq!(
            read(&store, "exp:past", false).await,
            [(String::from("exp:past"), json!(5))]
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn state_blob_prefix_is_literal_for_wildcards_quotes_and_non_ascii() {
    with_temp_database(|db| async move {
        db.apply_migration().await;
        let store = db.store();
        let prefix = r"kudu_known:100%_o'brien\관측:";
        let first = format!("{prefix}a");
        let second = format!("{prefix}b'; DROP TABLE mandatory_monitoring_state_blobs; --");
        let blob = json!({"note": "it's 100% _literal_ \\ 관측", "quote": "\""});
        save(&store, &first, blob.clone(), None).await;
        save(&store, &second, json!(2), None).await;
        // Each decoy would match if one special character were interpreted or lost.
        for decoy in [
            r"kudu_known:100XYZ_o'brien\관측:a",
            r"kudu_known:100%Zo'brien\관측:a",
            r"kudu_known:100%_obrien\관측:a",
            r"kudu_known:100%_o''brien\관측:a",
            r"kudu_known:100%_o'brien관측:a",
            r"kudu_known:100%_o'brien\관찰:a",
        ] {
            save(&store, decoy, json!(0), None).await;
        }

        assert_eq!(
            keys(&read(&store, prefix, true).await),
            [first.as_str(), second.as_str()]
        );
        assert_eq!(read(&store, &first, false).await, [(first.clone(), blob)]);
        assert_eq!(
            read(&store, &second, false).await,
            [(second.clone(), json!(2))]
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn arg_snapshots_upsert_per_subscription_and_hydrate() {
    with_temp_database(|db| async move {
        db.apply_migration().await;
        let store = db.store();
        assert!(store.load_arg_snapshots().await.expect("empty").is_empty());

        let mut first = ArgSecuritySnapshot {
            subscription_id: String::from("Example-Subscription-A"),
            ..ArgSecuritySnapshot::default()
        };
        first
            .stopped_app_ids
            .insert(String::from("/apps/o'brien-관측"));
        let other = ArgSecuritySnapshot {
            subscription_id: String::from("example-subscription-b"),
            ..ArgSecuritySnapshot::default()
        };
        assert_eq!(store.persist_arg_snapshot(&first, 1_000).await, Ok(true));
        assert_eq!(store.persist_arg_snapshot(&other, 1_000).await, Ok(true));
        let loaded = store.load_arg_snapshots().await.expect("load");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded["example-subscription-a"], first);
        assert_eq!(loaded["example-subscription-b"], other);

        first
            .slots
            .insert(String::from("/apps/web"), String::from("staging"));
        first.stopped_app_ids.clear();
        assert_eq!(store.persist_arg_snapshot(&first, 2_000).await, Ok(true));
        // A second handle models a restarted observer.
        let reloaded = db.store().load_arg_snapshots().await.expect("reload");
        assert_eq!(reloaded.len(), 2);
        assert_eq!(reloaded["example-subscription-a"], first);
        assert_eq!(reloaded["example-subscription-b"], other);
        assert_eq!(
            query(
                &db.admin,
                "SELECT updated_at_ms::text FROM mandatory_monitoring_arg_snapshots \
                 ORDER BY subscription_id;",
            )
            .await,
            [["2000"], ["1000"]]
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn baselines_upsert_and_hydrate_day_bucket_series() {
    const ROWS: &str = "SELECT resource_id, sample_days::text, avg_15m::text, updated_at_ms::text \
                        FROM mandatory_monitoring_baselines;";
    with_temp_database(|db| async move {
        db.apply_migration().await;
        let store = db.store();
        let resource = "/Apps/O'Brien-관측";
        let stored = "/apps/o'brien-관측";

        let saved = store
            .persist_baseline(resource, "Requests", 3, 2, 1.5, 1_000)
            .await;
        assert_eq!(saved, Ok(true));
        assert_eq!(query(&db.admin, ROWS).await, [[stored, "2", "1.5", "1000"]]);
        // A scalar-only row has no series to hydrate.
        assert!(store.load_baseline_series().await.expect("load").is_empty());

        for (sample_days, avg, at, buckets) in [
            (3_u16, 2.5, 2_000_i64, json!({"2026-01-01": 2.5})),
            (4, 3.5, 3_000, json!({"2026-01-02": 3.5})),
        ] {
            let sql = build_upsert_baseline_series_sql(
                resource,
                "Requests",
                3,
                sample_days,
                avg,
                &buckets,
                at,
            )
            .expect("series sql");
            assert_eq!(store.execute_upserts(&[sql]).await, Ok(true));
            assert_eq!(
                store.load_baseline_series().await.expect("load"),
                [(String::from(stored), String::from("Requests"), 3, buckets)]
            );
        }
        assert_eq!(query(&db.admin, ROWS).await, [[stored, "4", "3.5", "3000"]]);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn missing_tables_are_reported_instead_of_read_as_empty() {
    with_temp_database(|db| async move {
        ensure_runtime_role(&db.admin).await;
        let store = db.store();
        let snapshot = ArgSecuritySnapshot {
            subscription_id: String::from("example-subscription"),
            ..ArgSecuritySnapshot::default()
        };
        let errors = [
            store.load_arg_snapshots().await.map(drop),
            store.load_state_blobs("arm_ring", false, 0).await.map(drop),
            store.load_baseline_series().await.map(drop),
            store.persist_arg_snapshot(&snapshot, 0).await.map(drop),
            store
                .persist_baseline("/apps/web", "Requests", 0, 1, 1.0, 0)
                .await
                .map(drop),
            store
                .persist_state_blob("arm_ring", &json!(1), 0, None)
                .await
                .map(drop),
        ];
        for result in errors {
            let error = result.expect_err("missing schema must fail");
            assert!(error.starts_with("pg_schema_missing: "), "{error}");
            for table in MANDATORY_OBSERVER_TABLES {
                assert!(error.contains(table), "{error}");
            }
        }

        // The same handle recovers once the migration is applied.
        query(&db.admin, STATE_MIGRATION).await;
        assert_eq!(
            store.load_state_blobs("arm_ring", false, 0).await,
            Ok(vec![])
        );

        query(&db.admin, "DROP TABLE mandatory_monitoring_state_blobs;").await;
        let error = store
            .load_state_blobs("arm_ring", false, 0)
            .await
            .expect_err("dropped table must fail");
        assert!(error.starts_with("pg_load_state_blobs_failed: "), "{error}");
        let error = db
            .store()
            .load_state_blobs("arm_ring", false, 0)
            .await
            .expect_err("partial schema must fail");
        assert_eq!(
            error,
            "pg_schema_missing: mandatory_monitoring_state_blobs \
             (apply the core-control-plane database migrations)"
        );
    })
    .await;
}
