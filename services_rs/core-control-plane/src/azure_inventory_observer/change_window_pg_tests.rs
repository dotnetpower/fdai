// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests: no change of Azure is missed, and none is reported twice.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database, TempDb};
use super::super::tests::TestResult;
use super::*;
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;
use fdai_http_runtime::axum;
use std::sync::Mutex;

const HOUR: i64 = 60 * 60_000;
const SUB: &str = "sub-test";

/// The change history of Azure: the age in minutes and the name of each deleted disk. `None` refuses.
#[derive(Clone, Default)]
struct Azure(Arc<Mutex<Option<Vec<(i64, &'static str)>>>>);

impl Azure {
    fn set(&self, changes: Option<&[(i64, &'static str)]>) {
        *self.0.lock().expect("azure") = changes.map(<[_]>::to_vec);
    }

    async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let azure = self.clone();
        let app = axum::Router::new().fallback(move |body: String| {
            use axum::http::StatusCode;
            let group = json!([{ "id": "/subscriptions/sub-test/resourceGroups/rg-test", "name": "rg-test",
                "type": "microsoft.resources/subscriptions/resourcegroups", "subscriptionId": SUB,
                "location": "example-region", "properties": { "provisioningState": "Succeeded" } }]);
            let reply = if body.contains("resourcechanges") {
                let from = body.split(">= datetime(").nth(1).and_then(|rest| rest.split(')').next());
                let from = from.and_then(parse_iso8601_utc_ms).expect("the query names its start");
                match azure.0.lock().expect("azure").clone() {
                    None => return std::future::ready((StatusCode::INTERNAL_SERVER_ERROR, String::from("{}"))),
                    Some(changes) => rows(&changes).into_iter().filter(|row| at(row) >= from).collect(),
                }
            } else if body.contains("ResourceContainers") {
                group
            } else {
                json!([])
            };
            let reply = json!({ "data": reply, "resultTruncated": "false", "value": [] });
            std::future::ready((StatusCode::OK, reply.to_string()))
        });
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }
}

/// The base of the ages, so that a change keeps its time for the whole test.
fn test_start() -> i64 {
    static START: OnceLock<i64> = OnceLock::new();
    *START.get_or_init(current_unix_ms)
}

fn rows(changes: &[(i64, &str)]) -> Vec<Value> {
    let mut sorted = changes.to_vec();
    sorted.sort_by_key(|(age, _)| -age);
    let row = |(age, name): &(i64, &str)| {
        json!({ "changeTime": format_iso_utc(test_start() - age * 60_000), "changeType": "Delete",
                "targetResourceId": format!("/subscriptions/sub-test/resourceGroups/rg-test/providers/Microsoft.Compute/disks/{name}"),
                "changedBy": "someone", "changes": {}, "subscriptionId": SUB, "resourceGroup": "rg-test" })
    };
    sorted.iter().map(row).collect()
}

fn at(row: &Value) -> i64 {
    row["changeTime"].as_str().and_then(parse_iso8601_utc_ms).expect("time")
}

async fn cell(db: &TempDb, sql: &str) -> String {
    query(&db.config, sql).await.first().map(|row| row[0].clone()).unwrap_or_default()
}

/// The disks that have a change node.
async fn known(db: &TempDb) -> String {
    let sql = "SELECT coalesce(string_agg(regexp_replace(properties->>'name', '.* ', ''), ' ' \
         ORDER BY properties->>'name'), '') FROM ontology_resource WHERE object_type = 'Change'";
    cell(db, sql).await
}

async fn start_hours_ago(db: &TempDb) -> i64 {
    let sql = format!("SELECT value->>'{}' FROM state_kv WHERE key = '{WINDOW_KEY}'", scope_of(SUB));
    let start: i64 = cell(db, &sql).await.parse().expect("a stored start");
    (current_unix_ms() - start) / HOUR
}

async fn set_start(db: &TempDb, ago_ms: i64) {
    let start = json!({ (scope_of(SUB)): current_unix_ms() - ago_ms }).to_string();
    let sql = format!(
        "INSERT INTO state_kv (key, value) VALUES ('{WINDOW_KEY}', '{start}'::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"
    );
    query(&db.config, &sql).await;
}

/// One read and what it stored: the names of the disks that count as changed.
async fn round(db: &TempDb, base: &str) -> Result<Vec<String>, String> {
    // A new observer is a service that was started again.
    let observer = db.observer(base).await;
    let (parts, errors) = observer.read_changes(base, "token", &[String::from(SUB)]).await;
    let mut changed = Vec::new();
    for part in &parts {
        changed.extend(store_changes(&db.config, part, 1, &format_utc_rfc3339_now(), &Default::default()).await);
    }
    match errors.into_iter().next() {
        Some(err) => Err(err),
        None => Ok(changed.iter().map(|id| id.rsplit('/').next().unwrap_or("").to_string()).collect()),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn no_change_is_missed_after_a_long_stop_and_none_counts_twice() {
    with_temp_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let azure = Azure::default();
        let base = azure.serve().await;

        // A new installation starts with the last 20 minutes and not with the whole history.
        azure.set(Some(&[(180, "old"), (10, "a")]));
        assert_eq!(round(&db, &base).await?, ["a"]);
        assert_eq!(round(&db, &base).await?, [""; 0], "the same change came again");
        assert_eq!(known(&db).await, "a");

        // The service was off for five hours, and the first read after that fails.
        set_start(&db, 5 * HOUR).await;
        azure.set(None);
        assert!(round(&db, &base).await.is_err());
        assert_eq!(start_hours_ago(&db).await, 5, "a failed read moves nothing");
        azure.set(Some(&[(290, "first"), (180, "old"), (10, "a"), (1, "b")]));
        assert_eq!(round(&db, &base).await?, ["first", "old", "b"]);
        assert_eq!(start_hours_ago(&db).await, 0);
        assert_eq!(known(&db).await, "a b first old");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_read_that_ends_early_goes_on_after_its_last_change() {
    with_temp_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let azure = Azure::default();
        let base = azure.serve().await;
        set_start(&db, 9 * HOUR).await;
        let page = |changes: &[(i64, &str)]| ArgQueryPageResult {
            rows: rows(changes),
            complete: false,
            constraints: Vec::new(),
        };
        let cut = ReadChanges {
            subscriptions: vec![String::from(SUB)],
            from_ms: current_unix_ms() - 9 * HOUR,
            started_ms: current_unix_ms(),
            page: page(&[(500, "a"), (400, "b")]),
        };
        assert_eq!(store_changes(&db.config, &cut, 1, &format_utc_rfc3339_now(), &Default::default()).await.len(), 2);
        assert_eq!(start_hours_ago(&db).await, 6, "goes on after the change of 400 minutes ago");
        azure.set(Some(&[(500, "a"), (400, "b"), (300, "c")]));
        assert_eq!(round(&db, &base).await?, ["c"]);
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_updated_installation_goes_on_where_the_old_version_stopped() {
    with_temp_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let azure = Azure::default();
        let base = azure.serve().await;
        azure.set(Some(&[(300, "before"), (100, "during")]));
        let status = json!({ "lanes": { "arg_deep": { "completed_epoch_ms": current_unix_ms() - 3 * HOUR } } });
        let sql = format!("INSERT INTO state_kv (key, value) VALUES ('{OBSERVER_STATUS_KV_KEY}', '{status}'::jsonb) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value");
        query(&db.config, &sql).await;
        // The whole cycle uses the window, not only the read alone.
        let observer = db.observer(&base).await;
        observer.run_sync_once().await?;
        assert_eq!(known(&db).await, "during");
        assert_eq!(start_hours_ago(&db).await, 0);
        TestResult::Ok(())
    })
    .await;
}
