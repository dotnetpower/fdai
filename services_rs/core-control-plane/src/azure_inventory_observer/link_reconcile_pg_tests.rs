//! PostgreSQL integration tests for a first installation and for the repair of an older database.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database, TempDb, RESOURCE_GROUPS};
use super::super::tests::{mock_arm, TestResult};
use super::super::AzureInventoryObserverState;
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;

const STORAGE_ACCOUNT: &str = r#"{"value":[{"id":"/subscriptions/sub-test/resourceGroups/rg-test/providers/Microsoft.Storage/storageAccounts/st1","name":"st1","type":"Microsoft.Storage/storageAccounts","location":"example-region"}]}"#;

async fn observer(db: &TempDb) -> AzureInventoryObserverState {
    let arm = mock_arm(|path| {
        if path.ends_with("/resourcegroups") {
            (200, String::from(RESOURCE_GROUPS))
        } else if path.ends_with("/resources") {
            (200, String::from(STORAGE_ACCOUNT))
        } else {
            (200, String::from(r#"{"value":[]}"#))
        }
    })
    .await
    .expect("mock ARM");
    db.observer(&arm).await
}

async fn cell(db: &TempDb, sql: &str) -> String {
    query(&db.config, sql).await[0][0].clone()
}

/// `contains` links with their versions, and the count of unpinned Resource rows.
async fn topology(db: &TempDb) -> (String, String) {
    (
        cell(
            db,
            "SELECT count(*) || ':' || coalesce(string_agg(DISTINCT type_version, ','), '') \
             FROM ontology_link WHERE link_type = 'contains'",
        )
        .await,
        cell(
            db,
            "SELECT count(*) FROM ontology_resource \
             WHERE object_type = 'Resource' AND type_version IS NULL",
        )
        .await,
    )
}

const CATALOG_CONTENT: &str = "SELECT \
     (SELECT version FROM ontology_link_type WHERE name = 'contains') || ' ' || \
     (SELECT description = 'stale' FROM ontology_link_type WHERE name = 'attached_to') || ' ' || \
     (SELECT count(*) FROM ontology_resource WHERE id = 'retired.rule') || ' ' || \
     (SELECT count(*) FROM catalog_search_generation_document WHERE text = 'stale') || ' ' || \
     (SELECT value->>'status' FROM state_kv WHERE key = 'catalog-sync:repository')";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn first_cycle_links_resources_and_an_older_database_is_repaired() {
    with_temp_database(|db| async move {
        let observer = observer(&db).await;
        let root = resolve_repo_root();
        let zero = String::from("0");

        // First installation: the observer can win the race against the catalog sync.
        observer.run_fast_sync_once().await?;
        let (links, unpinned) = topology(&db).await;
        assert!(!links.starts_with("0:"), "no contains link on the first cycle: {links}");
        assert_eq!(unpinned, zero);

        let (receipt, written) = synchronize(&root, &db.config, false).await?;
        assert!(written);
        assert_eq!(receipt.failures, Vec::<String>::new());
        assert_eq!(cell(&db, CATALOG_CONTENT).await, "2.1.0 false 0 0 complete");
        observer.run_fast_sync_once().await?;
        let (current, _) = topology(&db).await;
        assert!(current.ends_with(":2.1.0"), "links keep an old version: {current}");
        assert!(!synchronize(&root, &db.config, false).await?.1, "a rerun writes nothing");

        // An older release: same row counts, other content, and rows without pins.
        query(
            &db.config,
            "UPDATE state_kv SET value = jsonb_set(value, '{catalog_digest}', '\"sha256:old\"') \
               WHERE key = 'catalog-sync:repository'; \
             UPDATE ontology_link_type SET description = 'stale'; \
             UPDATE catalog_search_generation_document SET text = 'stale'; \
             INSERT INTO ontology_resource (id, object_type, properties) \
               VALUES ('retired.rule', 'Rule', '{}'); \
             DELETE FROM ontology_link WHERE link_type = 'contains'; \
             UPDATE ontology_resource SET type_version = NULL, catalog_digest = NULL \
               WHERE object_type = 'Resource'",
        )
        .await;
        assert!(synchronize(&root, &db.config, false).await?.1);
        assert_eq!(cell(&db, CATALOG_CONTENT).await, "2.1.0 false 0 0 complete");
        observer.run_fast_sync_once().await?;
        assert_eq!(topology(&db).await, (current, zero));

        // An interrupted run and lost rows are both repaired under an unchanged digest.
        for damage in [
            "UPDATE state_kv SET value = jsonb_set(value, '{status}', '\"running\"') \
               WHERE key = 'catalog-sync:repository'",
            "DELETE FROM ontology_resource WHERE object_type = 'Rule'",
        ] {
            query(&db.config, damage).await;
            assert!(synchronize(&root, &db.config, false).await?.1, "not repaired: {damage}");
        }
        assert!(!synchronize(&root, &db.config, false).await?.1);
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_rejected_link_marks_the_cycle_partial() {
    with_temp_database(|db| async move {
        // The schema refuses a `contains` link of version 1.0.0.
        query(
            &db.config,
            "UPDATE ontology_link_type SET version = '1.0.0' WHERE name = 'contains'",
        )
        .await;
        observer(&db).await.run_fast_sync_once().await?;
        let campaign = cell(
            &db,
            "SELECT value->>'status' || ' ' || (value->'reason_codes')::text FROM state_kv \
             WHERE key = 'observation-campaign:source:inventory'",
        )
        .await;
        assert_eq!(campaign, r#"partial ["inventory_links_incomplete"]"#);
        TestResult::Ok(())
    })
    .await;
}
