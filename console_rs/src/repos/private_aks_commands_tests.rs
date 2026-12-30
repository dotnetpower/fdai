// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;
use crate::db::cell_str;
use crate::repos::test_graph::TestGraph;
use fdai_agents::promotion::{KILL_SWITCH_KEY, RUNTIME_POLICY_KEY};

fn spec(apply_changes: bool) -> PrivateAksJobSpec {
    PrivateAksJobSpec {
        approval_id: String::from("aks-observer-one"),
        approved_by: String::from("owner-1"),
        approval_reason: String::from("the owner checked the plan"),
        cluster_ref: String::from("one"),
        cluster_name: String::from("one"),
        resource_group: String::from("rg"),
        subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
        observer_namespace: String::from("fdai-observer"),
        observer_name: String::from("fdai-observer-one"),
        bundle_dir: PathBuf::from("/tmp"),
        files_written: Vec::new(),
        plan: fdai_contracts::aks_outbound_connector::ConfiguredDeploymentPlan::default(),
        auto_start_stopped_cluster: false,
        apply_changes,
    }
}

/// A change that leaves a file behind, so a test sees whether it ran.
async fn touch(db: &DbHandle, spec: &PrivateAksJobSpec, file: &std::path::Path) -> Result<i32, String> {
    let _ = std::fs::remove_file(file);
    let path = file.to_string_lossy().to_string();
    let limit = Duration::from_secs(10);
    run_change((db, spec, "touch"), "touch", &[&path], None, limit).await.map(|done| done.exit_code)
}

#[tokio::test]
async fn no_change_starts_without_a_database() {
    let file = std::env::temp_dir().join(format!("fdai-no-db-{}", std::process::id()));
    let error = touch(&DbHandle::from_dsn_opt(None, true), &spec(true), &file).await.expect_err("refused");
    assert!(error.contains("was not started"), "{error}");
    assert!(!file.exists());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_change_needs_a_stored_record_and_obeys_the_emergency_stop() {
    let graph = TestGraph::create("aks_changes", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
               updated_at timestamptz NOT NULL DEFAULT now())",
        )
        .await;
    let db = graph.writable();
    let file = std::env::temp_dir().join(format!("fdai-change-{}", std::process::id()));
    let records = "SELECT value->>'state', value->>'approved_by', value->'result'->>'exit_code' FROM state_kv \
        WHERE key LIKE 'aks-observer-change:%'";

    assert!(touch(&db, &spec(false), &file).await.is_err(), "a trial run changes nothing");
    for (key, value) in [
        (KILL_SWITCH_KEY, "{\"stopped\": true}"),
        (RUNTIME_POLICY_KEY, "{\"changes\": {\"autonomy_profile\": \"strict-readonly\"}}"),
    ] {
        graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ('{key}', '{value}')")).await;
        let error = touch(&db, &spec(true), &file).await.expect_err("stopped");
        assert!(error.contains("an operator stopped all changes"), "{error}");
        graph.run(&format!("DELETE FROM state_kv WHERE key = '{key}'")).await;
    }
    assert!(!file.exists());
    assert!(db.query_readonly(records).await.expect("records").rows.is_empty());

    assert_eq!(touch(&db, &spec(true), &file).await, Ok(0));
    assert!(file.exists());
    let rows = db.query_readonly(records).await.expect("records").rows;
    let row: Vec<String> = (0..3).map(|cell| cell_str(&rows[0], cell)).collect();
    assert_eq!((rows.len(), row), (1, vec!["command_succeeded".into(), "owner-1".into(), "0".into()]));

    // The record cannot be stored, so the command does not run.
    graph
        .run(
            "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
               RAISE EXCEPTION 'full'; END $$; \
             CREATE TRIGGER refuse BEFORE INSERT ON state_kv FOR EACH ROW EXECUTE FUNCTION refuse()",
        )
        .await;
    let error = touch(&db, &spec(true), &file).await.expect_err("no record");
    assert!(error.contains("its record could not be stored"), "{error}");
    assert!(!file.exists());
    graph.remove().await;
}
