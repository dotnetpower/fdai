// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A temporary PostgreSQL database with the full shipped schema, for integration tests.
//!
//! The first test applies every migration once to a template database. Each test then copies the
//! template, so it is isolated and still fast.
#![allow(clippy::expect_used, clippy::panic)]

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgQueryResult, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";
const ROLE_LOCK: i64 = 7_402_155_001;

pub(crate) struct TestDatabase {
    pub(crate) cfg: PgConnectionConfig,
    #[allow(dead_code)] // Not every crate that shares this file needs it.
    pub(crate) dsn: String,
    /// One connection for all queries of a test. A new one for each query uses up the local ports.
    client: tokio::sync::Mutex<Option<PgWireClient>>,
}

impl TestDatabase {
    pub(crate) async fn query(&self, sql: &str) -> Vec<Vec<String>> {
        let mut client = self.client.lock().await;
        if client.is_none() {
            *client = Some(PgWireClient::connect(&self.cfg).await.expect("connect"));
        }
        rows(client.as_mut().expect("connection").simple_query(sql).await, sql)
    }

    pub(crate) async fn scalar(&self, sql: &str) -> String {
        self.query(sql).await.remove(0).remove(0)
    }
}

async fn query(cfg: &PgConnectionConfig, sql: &str) -> Vec<Vec<String>> {
    let mut client = PgWireClient::connect(cfg).await.expect("connect");
    let result = client.simple_query(sql).await;
    let _ = client.terminate().await;
    rows(result, sql)
}

fn rows(result: Result<PgQueryResult, String>, sql: &str) -> Vec<Vec<String>> {
    result
        .unwrap_or_else(|e| panic!("query failed: {e}\nSQL: {}", &sql[..sql.len().min(400)]))
        .rows
        .into_iter()
        .map(|row| row.into_iter().map(Option::unwrap_or_default).collect())
        .collect()
}

fn with_database(cfg: &PgConnectionConfig, name: &str) -> PgConnectionConfig {
    let mut cfg = cfg.clone();
    cfg.database = name.to_string();
    cfg
}

fn migrations() -> (String, Vec<String>) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).expect("migration file");
    let order: Value = serde_json::from_str(&read("0000_execution_order.json")).expect("order");
    let files: Vec<String> = order["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| read(file.as_str().expect("file name")))
        .collect();
    let digest = fdai_contracts::digest::sha256_prefixed_hex(files.concat().as_bytes());
    (format!("fdai_schema_{}", &digest[7..23]), files)
}

/// Waits until no other test changes roles. All databases of a server share the roles, and
/// PostgreSQL rejects two changes to one role at the same time ("tuple concurrently updated").
///
/// `server` must be the configuration of the DSN itself, because an advisory lock belongs to one
/// database. The lock ends with the returned connection.
async fn lock_roles(server: &PgConnectionConfig) -> PgWireClient {
    let mut lock = PgWireClient::connect(server).await.expect("connect");
    // Poll, because the client gives up on a query that waits for several seconds.
    let try_lock = format!("SELECT pg_try_advisory_lock({ROLE_LOCK})::text");
    while lock.simple_query(&try_lock).await.expect("lock").rows[0][0].as_deref() != Some("true") {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    lock
}

/// Runs the `DO $role$` block of a shipped role migration, without its grants on tables that a
/// small test database does not have.
#[allow(dead_code)] // Not every crate that shares this file needs it.
pub(crate) async fn create_role(server: &PgConnectionConfig, migration: &str) {
    let start = migration.find("DO $role$").expect("role block start");
    let end = "$role$;";
    let length = migration[start..].find(end).expect("role block end") + end.len();
    let lock = lock_roles(server).await;
    query(server, &migration[start..start + length]).await;
    let _ = lock.terminate().await;
}

/// Returns the name of the template database, and creates it if this server has none yet.
pub(crate) async fn ensure_template(server: &PgConnectionConfig) -> String {
    let (template, files) = migrations();
    let lock = lock_roles(server).await;
    let ready = format!("SELECT 1 FROM pg_database WHERE datname = '{template}'");
    if query(server, &ready).await.is_empty() {
        let building = format!("{template}_building");
        query(server, &format!("DROP DATABASE IF EXISTS {building} WITH (FORCE)")).await;
        query(server, &format!("CREATE DATABASE {building} TEMPLATE template0")).await;
        let target = with_database(server, &building);
        for sql in files {
            // PostgreSQL refuses to build an index concurrently in a multi-statement query.
            if sql.contains("CONCURRENTLY") {
                for statement in sql.split("-- Statement ").skip(1) {
                    query(&target, &format!("-- {statement}")).await;
                }
            } else {
                query(&target, &sql).await;
            }
        }
        query(server, &format!("ALTER DATABASE {building} RENAME TO {template}")).await;
    }
    let _ = lock.terminate().await;
    template
}

/// Removing the files of a database can outlast the statement timeout on a busy disk. That says
/// nothing about the test, so this tries again and never fails.
async fn drop_database(server: &PgConnectionConfig, name: &str) {
    for _ in 0..5 {
        let mut client = PgWireClient::connect(server).await.expect("connect");
        let dropped = client
            .simple_query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
            .await
            .is_ok();
        let _ = client.terminate().await;
        if dropped {
            return;
        }
    }
    eprintln!("could not drop the test database {name}");
}

pub(crate) async fn with_test_database<F, Fut>(body: F)
where
    F: FnOnce(TestDatabase) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    let dsn = std::env::var(DSN_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| panic!("{DSN_ENV} is not set: this test needs a disposable server"));
    let server = PgConnectionConfig::from_dsn(&dsn).expect("valid DSN");
    let template = ensure_template(&server).await;
    let name = format!(
        "fdai_test_{}_{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    query(&server, &format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")).await;
    query(&server, &format!("CREATE DATABASE {name} TEMPLATE {template}")).await;
    let (prefix, options) = dsn.split_once('?').map_or((dsn.as_str(), ""), |(a, b)| (a, b));
    let base = prefix.rsplit_once('/').expect("DSN with a database").0;
    let database = TestDatabase {
        cfg: with_database(&server, &name),
        dsn: format!("{base}/{name}?{options}"),
        client: tokio::sync::Mutex::default(),
    };
    let cfg = database.cfg.clone();
    let outcome = tokio::spawn(body(database)).await;
    PgWireClient::close_pooled(&cfg).await;
    drop_database(&server, &name).await;
    if let Err(failure) = outcome {
        std::panic::resume_unwind(failure.into_panic());
    }
}
