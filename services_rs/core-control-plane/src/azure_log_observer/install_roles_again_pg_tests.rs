// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests: an updated installation names its own earlier roles, and only those.
#![allow(clippy::expect_used)]

use super::super::install_roles::tests::{grant, installation, Grant, CORE, READER, STRANGER, SUB};
use super::super::{LogObserverConfig, activity_alerts, parse_activity_log_events, persistence::persist_activity_outcome, ActivityLogOutcome};
use super::*;
use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use crate::test_database::{with_test_database, TestDatabase};

/// Stores the alerts as a version did that knew nothing about installations.
async fn alert(db: &TestDatabase, grants: &[Grant]) {
    let events: Vec<Value> = grants.iter().flat_map(Grant::records).collect();
    let read = ActivityLogOutcome {
        subscription_id: SUB.into(),
        status: "healthy".into(),
        coverage: "ready".into(),
        freshness: "fresh".into(),
        duration_ms: 1,
        events: parse_activity_log_events(&json!({ "value": events }), SUB, false),
        error: None,
        windows: Default::default(),
    };
    let alerts = activity_alerts::plan(&read, &ActiveMutes::default());
    assert_eq!(alerts.threats.len(), grants.len());
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
    persist_activity_outcome(&mut client, &read, &alerts.threats, Duration::ZERO, "2026-12-30T12:00:00Z").await.expect("stored");
}

/// Severity, state and note of every alert, by the number of its role.
async fn notes(db: &TestDatabase) -> String {
    db.scalar(
        "SELECT string_agg(concat_ws(' ', right(value->>'resource', 1), lower(value->>'severity'), value->>'state', value->>'fdai_installed'), ', ' \
         ORDER BY right(value->>'resource', 1)) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'",
    )
    .await
}

async fn check(db: &TestDatabase, installation: &Installation, log: Result<Vec<Value>, String>) -> Result<bool, String> {
    let get = |_: String| -> SourceFuture<'_, Value> {
        let page = log.clone().map(|events| json!({ "value": events }));
        Box::pin(async move { page })
    };
    let mut state = AzureLogObserverState::from_env();
    let config = LogObserverConfig { subscription_id: Some(SUB.into()), ..LogObserverConfig::clone(&state.config) };
    state.config = config.into();
    state.note_earlier_roles(&get, &db.dsn, &db.cfg, installation).await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn proven_roles_get_a_note_and_nothing_else_changes() {
    with_test_database(|db| async move {
        // The tests of the roles use fixed times, which are over once this test runs after them.
        let mut done = installation();
        let mut grants = vec![grant(1, CORE, READER, ""), grant(2, STRANGER, READER, ""), grant(3, CORE, READER, "")];
        let log: Vec<Value> = grants.iter().flat_map(Grant::records).collect();
        // The third role was given once more after the installation, so its alert is about another act.
        grants[2].minute = 200;
        alert(&db, &grants).await;
        let before = "1 critical open, 2 critical open, 3 critical open";
        assert_eq!(notes(&db).await, before);

        assert_eq!(check(&db, &done, Err(String::from("http_403"))).await, Err(String::from("http_403")));
        assert_eq!(notes(&db).await, before, "an unreadable log proves nothing, and it is read again");
        assert_eq!(check(&db, &done, Ok(log.clone())).await, Ok(true));
        let after = "1 critical open Reader, 2 critical open, 3 critical open";
        assert_eq!(notes(&db).await, after);
        assert_eq!(check(&db, &done, Err(String::from("not asked again"))).await, Ok(true));

        // The same role again is a new act without a note.
        grants[0].minute = 210;
        alert(&db, &grants[..1]).await;
        assert_eq!(notes(&db).await, before);

        // While it is being installed, nothing is decided.
        done.database_since_ms = now_ms();
        assert_eq!(check(&db, &done, Ok(log)).await, Ok(false));
    })
    .await;
}
