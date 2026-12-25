//! PostgreSQL integration tests for the cross-process inventory cycle lock (issue 3002).
//!
//! Advisory locks are per database, so each test creates its own temporary database, applies the
//! shipped migrations, and drops the database even when it fails.
#![allow(clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json;

use super::super::tests::{loopback_observer, mock_arm, TestResult};
use super::super::AzureInventoryObserverState;
use super::*;

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";
pub(in super::super) const RESOURCE_GROUPS: &str = r#"{"value":[{"id":"/subscriptions/sub-test/resourceGroups/rg-test","name":"rg-test","type":"Microsoft.Resources/resourceGroups","location":"example-region"}]}"#;

pub(in super::super) async fn query(cfg: &PgConnectionConfig, sql: &str) -> Vec<Vec<String>> {
    let mut client = PgWireClient::connect(cfg).await.expect("connect");
    let result = client.simple_query(sql).await;
    let _ = client.terminate().await;
    result
        .unwrap_or_else(|e| panic!("query failed: {e}\nSQL: {sql}"))
        .rows
        .into_iter()
        .map(|row| row.into_iter().map(Option::unwrap_or_default).collect())
        .collect()
}

#[derive(Clone)]
pub(in super::super) struct TempDb {
    pub(in super::super) config: PgConnectionConfig,
    dsn: String,
}

impl TempDb {
    async fn apply_migrations(&self) {
        // Roles are cluster-wide, so two migration chains must not run at once.
        static MIGRATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _serial = MIGRATING.lock().await;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        let order = std::fs::read_to_string(root.join("0000_execution_order.json"))
            .expect("migration order");
        let order: serde_json::Value = serde_json::from_str(&order).expect("migration order JSON");
        let mut config = self.config.clone();
        config.options = Some(String::from(
            "-c statement_timeout=120000 -c lock_timeout=30000",
        ));
        let mut client = PgWireClient::connect(&config).await.expect("connect");
        for file in order["files"].as_array().expect("migration files") {
            let file = file.as_str().expect("migration file name");
            let sql = std::fs::read_to_string(root.join(file)).expect("migration file");
            // One file is one query, which PostgreSQL treats as a transaction. An empty test
            // database gets the same indexes without the concurrent build.
            client
                .simple_query(&sql.replace("INDEX CONCURRENTLY", "INDEX"))
                .await
                .unwrap_or_else(|e| panic!("migration {file} failed: {e}"));
            client.simple_query("RESET ALL").await.expect("reset session");
        }
        let _ = client.terminate().await;
    }

    /// Everything a cycle persists that these tests care about, campaign receipts included.
    async fn persisted(&self) -> Vec<Vec<String>> {
        query(
            &self.config,
            "SELECT key, value::text FROM state_kv \
             UNION ALL SELECT id, properties::text FROM ontology_resource ORDER BY 1",
        )
        .await
    }

    async fn resource_count(&self) -> String {
        query(
            &self.config,
            "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'",
        )
        .await[0][0]
            .clone()
    }

    pub(in super::super) async fn observer(&self, arm: &str) -> AzureInventoryObserverState {
        loopback_observer(String::from(arm), self.dsn.clone())
            .await
            .expect("loopback observer")
    }

    async fn hold_lock(&self) -> CycleLock {
        CycleLock::try_acquire(&self.dsn)
            .await
            .expect("lock query")
            .expect("lock is free")
    }
}

pub(in super::super) async fn with_temp_database<F, Fut>(body: F)
where
    F: FnOnce(TempDb) -> Fut + 'static,
    Fut: Future<Output = TestResult> + 'static,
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
        "fdai_inv_test_{}_{nanos}_{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    query(
        &server,
        &format!("CREATE DATABASE {name} TEMPLATE template0;"),
    )
    .await;

    let mut config = server.clone();
    config.database = name.clone();
    let (base, params) = dsn.split_once('?').unwrap_or((dsn.as_str(), ""));
    let (authority, _) = base.rsplit_once('/').expect("DSN names a database");
    let database = TempDb {
        config,
        dsn: format!("{authority}/{name}?{params}"),
    };
    // A local set catches a panic of the body without requiring its future to be `Send`.
    let outcome = tokio::task::LocalSet::new()
        .run_until(async move {
            tokio::task::spawn_local(async move {
                database.apply_migrations().await;
                body(database).await.map_err(|e| e.to_string())
            })
            .await
        })
        .await;

    query(&server, &format!("DROP DATABASE {name} WITH (FORCE);")).await;
    match outcome {
        Ok(result) => result.expect("test body"),
        Err(failure) => std::panic::resume_unwind(failure.into_panic()),
    }
}

async fn counting_arm(calls: Arc<AtomicUsize>, on_call: impl Fn() + Clone + Send + Sync + 'static) -> String {
    mock_arm(move |path| {
        calls.fetch_add(1, Ordering::SeqCst);
        on_call();
        if path.ends_with("/resourcegroups") {
            (200, String::from(RESOURCE_GROUPS))
        } else {
            (200, String::from(r#"{"value":[]}"#))
        }
    })
    .await
    .expect("mock ARM")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_lock_held_elsewhere_skips_without_azure_calls_or_writes() {
    with_temp_database(|db| async move {
        let calls = Arc::new(AtomicUsize::new(0));
        let arm = counting_arm(Arc::clone(&calls), || {}).await;
        let observer = db.observer(&arm).await;
        assert!(!observer.run_fast_sync_once().await?.is_skipped());
        let completed = observer.snapshot.read().await.clone();
        let persisted = db.persisted().await;
        assert!(persisted.iter().any(|row| row[1].contains("terminal_receipts")));
        let calls_before = calls.load(Ordering::SeqCst);
        let mut events = observer.events_tx.subscribe();

        let elsewhere = db.hold_lock().await;
        assert!(observer.run_fast_sync_once().await?.is_skipped());
        let skipped = observer.run_sync_once().await?;
        assert!(skipped.is_skipped());

        assert_eq!(calls.load(Ordering::SeqCst), calls_before);
        assert_eq!(db.persisted().await, persisted);
        assert!(events.try_recv().is_err());
        let skipped = skipped.into_snapshot();
        assert!(!skipped.running);
        assert_eq!(skipped.skipped_cycles, 2);
        assert!(skipped.last_skipped_at.is_some());
        assert_eq!(skipped.last_status, completed.last_status);
        assert_eq!(skipped.last_error, None);
        assert_eq!(skipped.last_completed_at, completed.last_completed_at);
        assert_eq!(skipped.cycle_seq, completed.cycle_seq);

        elsewhere.release().await;
        assert!(!observer.run_fast_sync_once().await?.is_skipped());
        assert!(calls.load(Ordering::SeqCst) > calls_before);
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_lock_session_detects_a_vanished_client_quickly() {
    with_temp_database(|db| async move {
        let lock = db.hold_lock().await;
        let mut session = lock.session.lock().await;
        for (name, expected) in [
            ("tcp_keepalives_idle", "30"),
            ("tcp_keepalives_interval", "10"),
            ("tcp_keepalives_count", "3"),
        ] {
            let shown = session.simple_query(&format!("SHOW {name}")).await?;
            assert_eq!(shown.rows[0][0].as_deref(), Some(expected), "{name}");
        }
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_one_shot_run_waits_a_bounded_time_for_the_lock() {
    with_temp_database(|db| async move {
        let calls = Arc::new(AtomicUsize::new(0));
        let arm = counting_arm(Arc::clone(&calls), || {}).await;
        let observer = db.observer(&arm).await;
        let elsewhere = db.hold_lock().await;
        let poll = Duration::from_millis(50);

        let gave_up = observer
            .run_sync_once_waiting(Duration::from_millis(200), poll)
            .await?;
        assert!(gave_up.is_skipped());
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let (outcome, ()) = tokio::join!(
            observer.run_sync_once_waiting(Duration::from_secs(20), poll),
            async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                elsewhere.release().await;
            }
        );
        assert!(!outcome?.is_skipped());
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn exactly_one_of_two_concurrent_observers_runs() {
    with_temp_database(|db| async move {
        let calls = Arc::new(AtomicUsize::new(0));
        let other_skipped = Arc::new(AtomicBool::new(false));
        let gate = Arc::clone(&other_skipped);
        // The winner stays inside its cycle until the loser has returned.
        let arm = counting_arm(Arc::clone(&calls), move || {
            tokio::task::block_in_place(|| {
                for _ in 0..1_000 {
                    if gate.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        })
        .await;
        let first = db.observer(&arm).await;
        let second = db.observer(&arm).await;
        let run = |observer: AzureInventoryObserverState| {
            let other_skipped = Arc::clone(&other_skipped);
            async move {
                let outcome = observer.run_fast_sync_once().await;
                if matches!(outcome, Ok(CycleOutcome::Skipped(_))) {
                    other_skipped.store(true, Ordering::SeqCst);
                }
                outcome
            }
        };

        let (a, b) = tokio::join!(run(first), run(second));

        assert_ne!(a?.is_skipped(), b?.is_skipped());
        // One fast cycle lists resource groups and resources once.
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(db.resource_count().await, "1");
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_lost_lock_session_writes_nothing() {
    with_temp_database(|db| async move {
        let calls = Arc::new(AtomicUsize::new(0));
        let armed = Arc::new(AtomicBool::new(true));
        let config = db.config.clone();
        let arm = counting_arm(Arc::clone(&calls), move || {
            if armed.swap(false, Ordering::SeqCst) {
                let terminated = tokio::task::block_in_place(|| {
                    tokio::runtime::Handle::current().block_on(query(
                        &config,
                        "SELECT pg_terminate_backend(pid, 5000) FROM pg_locks \
                         WHERE locktype = 'advisory' AND granted AND database = \
                         (SELECT oid FROM pg_database WHERE datname = current_database())",
                    ))
                });
                assert_eq!(terminated, [["t"]]);
            }
        })
        .await;
        let observer = db.observer(&arm).await;
        let persisted = db.persisted().await;

        let error = observer.run_fast_sync_once().await.err();

        assert_eq!(error.as_deref(), Some("state_store_lock_lost"));
        assert_eq!(db.persisted().await, persisted);
        assert!(!observer.snapshot.read().await.running);
        assert!(!observer.run_fast_sync_once().await?.is_skipped());
        assert_eq!(db.resource_count().await, "1");
        Ok(())
    })
    .await;
}
