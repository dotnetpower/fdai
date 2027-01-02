// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests for resources that Azure no longer has.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database, TempDb};
use super::super::tests::TestResult;
use super::super::{json, Value};
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;
use fdai_http_runtime::axum;
use std::sync::{Arc, Mutex};

const GROUP: &str = "/subscriptions/sub-test/resourceGroups/rg-test";
const CAMPAIGN: &str = "observation-campaign:source:inventory";

/// The storage accounts that each Azure API names, and what the identity may read. An account whose
/// name starts with `x` is in the group `rg-old`, which exists only while the listing names one.
#[derive(Clone, Default)]
struct Azure(Arc<Mutex<(Vec<&'static str>, Vec<&'static str>, Value)>>, Arc<Mutex<Option<&'static str>>>);

impl Azure {
    fn set(&self, listing: &[&'static str], graph: &[&'static str]) {
        let mut state = self.0.lock().expect("azure");
        (state.0, state.1) = (listing.to_vec(), graph.to_vec());
    }

    fn permit(&self, actions: Value) {
        self.0.lock().expect("azure").2 = json!([{ "actions": actions, "notActions": [] }]);
    }

    async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let azure = self.clone();
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: String| {
            let (listing, graph, permissions) = azure.0.lock().expect("azure").clone();
            let group_of = |name: &str| if name.starts_with('x') { "rg-old" } else { "rg-test" };
            let account = |name: &&str| {
                let id = format!("{GROUP}/providers/Microsoft.Storage/storageAccounts/{name}");
                json!({ "id": id.replace("rg-test", group_of(name)),
                        "name": name, "type": "microsoft.storage/storageaccounts",
                        "location": "example-region", "subscriptionId": "sub-test",
                        "resourceGroup": group_of(name), "properties": { "provisioningState": "Succeeded" } })
            };
            let group = json!([{ "id": GROUP, "name": "rg-test", "location": "example-region",
                "type": "microsoft.resources/subscriptions/resourcegroups", "subscriptionId": "sub-test",
                "properties": { "provisioningState": "Succeeded" } }]);
            let mut listed_group = group.clone();
            if let Some(state) = *azure.1.lock().expect("group state") {
                listed_group[0]["properties"]["provisioningState"] = json!(state);
            }
            let path = uri.path().to_ascii_lowercase();
            let wanted = path.split("/resourcegroups/").nth(1).and_then(|rest| rest.split('/').next());
            if wanted == Some("rg-old") && !listing.iter().any(|name| name.starts_with('x')) {
                let error = json!({ "error": { "code": "ResourceGroupNotFound" } });
                return std::future::ready((axum::http::StatusCode::NOT_FOUND, error.to_string()));
            }
            let reply = if path.contains("resourcegraph") {
                let data = if body.contains("\"ResourceContainers ") || body.contains("\\nResourceContainers ") {
                    group
                } else if body.contains("\"Resources | project") || body.contains("\\nResources | project") {
                    graph.iter().map(account).collect()
                } else {
                    json!([])
                };
                json!({ "data": data, "resultTruncated": "false" })
            } else if path.ends_with("/resourcegroups") {
                json!({ "value": listed_group })
            } else if path.ends_with("/resources") {
                let listed = listing.iter().filter(|name| wanted.is_none_or(|group| group == group_of(name)));
                let without_properties = |name: &&str| {
                    let mut row = account(name);
                    row.as_object_mut().expect("row").remove("properties");
                    row
                };
                json!({ "value": listed.map(without_properties).collect::<Vec<_>>() })
            } else if path.ends_with("/permissions") {
                json!({ "value": permissions })
            } else if let Some(name) = wanted {
                let id = format!("/subscriptions/sub-test/resourceGroups/{name}");
                json!({ "id": id, "name": name, "location": "example-region",
                        "type": "Microsoft.Resources/resourceGroups", "properties": { "provisioningState": "Succeeded" } })
            } else {
                json!({ "value": [] })
            };
            std::future::ready((axum::http::StatusCode::OK, reply.to_string()))
        });
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }
}

async fn cell(db: &TempDb, sql: &str) -> String {
    query(&db.config, sql).await[0][0].clone()
}

async fn accounts(db: &TempDb) -> String {
    let sql = "SELECT coalesce(string_agg(properties->>'name', ' ' ORDER BY id), '') \
         FROM ontology_resource WHERE id LIKE '%/storageaccounts/%' AND object_type = 'Resource'";
    cell(db, sql).await
}

async fn campaign(db: &TempDb) -> String {
    let sql = format!(
        "SELECT value->>'status' || ' ' || (value->'reason_codes')::text || ' ' || (value->>'deleted_count') \
         FROM state_kv WHERE key = '{CAMPAIGN}'"
    );
    cell(db, &sql).await
}

/// Moves everything that the observer remembers this far into the past. The scans went on meanwhile.
async fn let_time_pass(db: &TempDb, minutes: u32) {
    let sql = format!(
        "UPDATE ontology_resource SET updated_at = updated_at - INTERVAL '{minutes} minutes'; \
         UPDATE state_kv SET value = (SELECT jsonb_object_agg(part.key, \
             CASE WHEN jsonb_typeof(part.value) <> 'object' THEN part.value ELSE (SELECT coalesce(jsonb_object_agg(e.key, e.value::text::bigint - {minutes} * 60000), '{{}}') \
              FROM jsonb_each(CASE WHEN jsonb_typeof(part.value) = 'object' THEN part.value ELSE '{{}}' END) e) END) FROM jsonb_each(value) part) \
         WHERE key = '{}'",
        super::MEMORY_KEY
    );
    query(&db.config, &sql).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_deleted_resource_stays_deleted_while_resource_graph_is_late() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a", "b", "c"], &["a", "b", "c"]);
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c");

        azure.set(&["a", "b"], &["a", "b", "c"]);
        for _ in 0..2 {
            observer.run_fast_sync_once().await?;
            assert_eq!(accounts(&db).await, "a b");
            observer.run_sync_once().await?;
            assert_eq!(accounts(&db).await, "a b", "Resource Graph brought it back");
        }

        let finding = async || {
            let row = json!({ "properties": { "status": { "code": "Unhealthy" }, "displayName": "Use a private endpoint",
                "resourceDetails": { "Id": format!("{GROUP}/providers/Microsoft.Storage/storageAccounts/c") } } });
            super::super::delta_changes::persist_cloud_security_posture_findings(
                &db.config, &[row], true, &[], true, &Default::default(), "2026-12-29T00:00:00Z",
            )
            .await;
            cell(&db, "SELECT count(*) FROM ontology_finding WHERE state = 'open'").await
        };
        let resources = "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'";
        let total = cell(&db, resources).await;

        // Resource Graph can stay late for days. ARM confirms the deletion again and again.
        for _ in 0..8 {
            let_time_pass(&db, 11).await;
            observer.run_fast_sync_once().await?;
            observer.run_sync_once().await?;
            assert_eq!(accounts(&db).await, "a b", "Resource Graph brought it back later");
            // Defender also keeps its finding about the deleted resource.
            assert_eq!(finding().await, "0", "an alert about a deleted resource");
        }
        // The Core was off for a night, and Resource Graph answers first.
        let_time_pass(&db, 600).await;
        let stop = format!(
            "UPDATE state_kv SET value = jsonb_set(value, '{{last_run}}', to_jsonb((value->>'last_run')::bigint - 36000000)) WHERE key = '{}'",
            super::MEMORY_KEY
        );
        query(&db.config, &stop).await;
        observer.run_sync_once().await?;
        assert_eq!((accounts(&db).await.as_str(), finding().await.as_str()), ("a b", "0"), "after a night without the Core");
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b");
        assert_eq!(cell(&db, resources).await, total, "no part of it counts");

        // The same name is used again.
        azure.set(&["a", "b", "c"], &["a", "b", "c"]);
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c");
        assert_eq!(finding().await, "1", "the new resource has its own alert");
        let links = "SELECT count(*) FROM ontology_link WHERE link_type = 'contains' AND to_id LIKE '%/c'";
        assert_eq!(cell(&db, links).await, "1");

        // The memory ends, so a resource that only Resource Graph names is not hidden for ever.
        azure.set(&["a", "b"], &["a", "b", "c"]);
        observer.run_fast_sync_once().await?;
        let_time_pass(&db, 31).await;
        observer.run_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_group_that_is_being_deleted_is_recorded_once() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a"], &["a"]);
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        let rows = "SELECT count(*) FROM inventory_observation_journal WHERE subject_type = 'resource-group'";
        let state = "SELECT properties->'properties'->>'state' FROM ontology_resource WHERE properties->>'type' = 'resource-group'";
        let before: u32 = cell(&db, rows).await.parse()?;
        // Resource Graph keeps saying that the group is healthy.
        *azure.1.lock().expect("group state") = Some("Deleting");
        for _ in 0..3 {
            observer.run_fast_sync_once().await?;
            observer.run_sync_once().await?;
            assert_eq!(cell(&db, state).await, "Deleting");
        }
        assert_eq!(cell(&db, rows).await.parse::<u32>()?, before + 1);
        // The deletion failed, and the direct listing says so.
        *azure.1.lock().expect("group state") = None;
        observer.run_sync_once().await?;
        observer.run_fast_sync_once().await?;
        assert_eq!(cell(&db, state).await, "Succeeded");
        assert_eq!(cell(&db, rows).await.parse::<u32>()?, before + 2);
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_mass_deletion_is_held_until_full_read_access_confirms_it() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a", "b", "c", "d", "e", "f"], &[]);
        observer.run_fast_sync_once().await?;
        azure.set(&["a", "b"], &[]);

        // Access to a part of the resource types never confirms the deletion.
        azure.permit(json!(["Microsoft.Storage/*/read"]));
        let forget = "UPDATE state_kv SET value = value - 'scopes_read' WHERE key = 'inventory-observer:latest-status'";
        query(&db.config, forget).await;
        observer.run_fast_sync_once().await?;
        let_time_pass(&db, 11).await;
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c d e f");
        let read = "SELECT value->>'scopes_read' FROM state_kv WHERE key = 'inventory-observer:latest-status'";
        assert_eq!(cell(&db, read).await, "{}", "a partly read subscription counts as read");
        let held = r#"degraded ["scope_access_lost_tombstone_frozen", "subscription_access_is_partial"] 0"#;
        assert_eq!(campaign(&db).await, held);

        // Full access confirms it, but only after the resources stayed away for a while.
        azure.permit(json!(["*/read"]));
        azure.set(&["a", "b", "c", "d", "e", "f"], &[]);
        observer.run_fast_sync_once().await?;
        azure.set(&["a", "b"], &[]);
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c d e f");
        let_time_pass(&db, 11).await;
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b");
        assert_eq!(campaign(&db).await, "healthy [] 4");
        assert_ne!(cell(&db, read).await, "{}");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_deleted_group_of_a_limited_scan_blocks_no_deletion() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        query(
            &db.config,
            "INSERT INTO state_kv (key, value) VALUES ('settings:onboarding:azure-scope:v1', \
               '{\"scopes\":[{\"subscriptionId\":\"sub-test\",\"mode\":\"resourceGroups\", \
                 \"resourceGroups\":[\"rg-test\",\"rg-old\"]}]}')",
        )
        .await;
        azure.permit(json!(["*/read"]));
        azure.set(&["a", "b", "c", "x1", "x2", "x3", "x4"], &[]);
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await.split(' ').count(), 7);

        // Most resources were in the group that is gone, so the deletion waits as any other one.
        azure.set(&["a", "b", "c"], &[]);
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await.split(' ').count(), 7);
        let_time_pass(&db, 11).await;
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c");
        let groups = "SELECT string_agg(properties->>'name', ' ') FROM ontology_resource \
                      WHERE properties->>'type' = 'resource-group'";
        assert_eq!(cell(&db, groups).await, "rg-test");

        // The other group still reports what it loses, although the scope names the old one.
        azure.set(&["a", "b"], &[]);
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b");
        assert_eq!(campaign(&db).await, "healthy [] 1");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn parts_of_deleted_resources_go_and_a_failed_deletion_is_reported() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a", "b", "c"], &["a", "b", "c"]);
        observer.run_sync_once().await?;

        // A command of a removed machine, one of a removed group, and a second container.
        query(
            &db.config,
            "INSERT INTO ontology_resource (id, object_type, properties, updated_at) \
               SELECT replace(id, 'rg-test', rg) || '/providers/microsoft.compute/virtualmachines/vm/runcommands/' || rg, \
                      'Resource', '{\"type\":\"compute.vm-run-command\"}', NOW() - INTERVAL '1 hour' \
               FROM ontology_resource, (VALUES ('rg-test'), ('rg-gone')) AS g(rg) \
               WHERE properties->>'type' = 'resource-group'; \
             INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
               SELECT 'contains', o.id, l.to_id, '{}', l.type_version, l.catalog_digest \
               FROM ontology_link l JOIN ontology_resource r ON r.id = l.to_id \
                 JOIN ontology_resource o ON o.properties->>'name' = 'b' \
               WHERE l.link_type = 'contains' AND r.properties->>'name' = 'a'",
        )
        .await;
        let parents = "SELECT count(*) FROM ontology_link WHERE link_type = 'contains' AND to_id LIKE '%/a'";
        assert_eq!(cell(&db, parents).await, "2");
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, parents).await, "1");
        let commands = "SELECT count(*) FROM ontology_resource WHERE id LIKE '%/runcommands/%'";
        assert_eq!(cell(&db, commands).await, "0");

        // Something still refers to the deleted resource.
        query(
            &db.config,
            "CREATE TABLE holder (ref text REFERENCES ontology_resource (id)); \
             INSERT INTO holder SELECT id FROM ontology_resource WHERE id LIKE '%/c'",
        )
        .await;
        azure.set(&["a", "b"], &["a", "b"]);
        observer.run_fast_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c");
        assert_eq!(campaign(&db).await, r#"partial ["inventory_deletes_incomplete"] 0"#);
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_scan_ends_findings_only_in_the_subscriptions_that_it_read() {
    with_temp_database(|db| async move {
        let subscriptions = [String::from("sub-a"), String::from("Sub-B")];
        let group = |sub: &str| format!("/subscriptions/{sub}/resourceGroups/rg-test");
        for sub in &subscriptions {
            let sql = format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{}', 'Resource', '{{}}')",
                super::super::to_neutral_id(&group(sub))
            );
            query(&db.config, &sql).await;
        }
        let container = |sub: &str| json!({ "id": group(sub) });
        let policy = |sub: &str| {
            json!({ "properties": { "complianceState": "NonCompliant", "resourceId": group(sub),
                                    "policyDefinitionName": "example" } })
        };
        let unhealthy = |sub: &str| {
            json!({ "properties": { "status": { "code": "Unhealthy" }, "displayName": "Example",
                                    "resourceDetails": { "Id": group(sub) } } })
        };
        let scan = async |returned: &[&str], reported: &[&str]| {
            let rows: Vec<Value> = returned.iter().map(|sub| container(sub)).collect();
            let scopes = super::super::delta_changes::read_scopes(&subscriptions, &rows);
            super::super::delta_changes::persist_cloud_security_posture_findings(
                &db.config,
                &reported.iter().map(|sub| unhealthy(sub)).collect::<Vec<_>>(),
                true,
                &reported.iter().map(|sub| policy(sub)).collect::<Vec<_>>(),
                true,
                &scopes,
                "2026-12-26T00:00:00Z",
            )
            .await;
            cell(&db, "SELECT count(*) FILTER (WHERE state = 'open') || ' of ' || count(*) FROM ontology_finding").await
        };
        assert_eq!(scan(&["sub-a", "sub-b"], &["sub-a", "sub-b"]).await, "4 of 4");
        // After a start only the saved subscription is read, and the other one says nothing.
        assert_eq!(scan(&["sub-a"], &["sub-a"]).await, "4 of 4");
        assert_eq!(scan(&["sub-a", "sub-b"], &["sub-a", "sub-b"]).await, "4 of 4");
        // Azure read both and no longer reports one of them.
        assert_eq!(scan(&["sub-a", "sub-b"], &["sub-a"]).await, "2 of 4");
        assert_eq!(scan(&["sub-a"], &[]).await, "0 of 4");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_cve_counts_only_on_a_resource_of_the_inventory() {
    with_temp_database(|db| async move {
        let registry = "/subscriptions/sub-a/resourceGroups/rg/providers/Microsoft.ContainerRegistry/registries/acr";
        let deleted = "/subscriptions/sub-a/resourceGroups/gone/providers/Microsoft.Compute/virtualMachines/vm";
        let sql = format!(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{}', 'Resource', '{{}}')",
            super::super::to_neutral_id(registry)
        );
        query(&db.config, &sql).await;
        let row = |id: String, cves: &[&str]| {
            json!({ "properties": { "status": { "code": "Unhealthy" }, "displayName": "Update dpkg",
                                    "resourceDetails": { "Id": id }, "additionalData": { "cves": cves } } })
        };
        let scan = async |on_registry: &[&str]| {
            let rows = [
                row(format!("{registry}/securityEntityData/image"), on_registry),
                row(deleted.to_string(), &["CVE-2026-1001", "CVE-2026-9001"]),
            ];
            super::super::delta_changes::persist_cloud_security_posture_findings(
                &db.config, &rows, true, &[], true, &Default::default(), "2026-12-29T00:00:00Z",
            )
            .await;
            cell(&db, "SELECT (SELECT value->>'cves' || ' not ' || (value->>'unconfirmed_cves') FROM state_kv \
                         WHERE key = 'runtime:cloud-defender-cves:v1') || ' open ' || \
                         (SELECT string_agg(details->>'cve_ids', '|') FROM ontology_finding WHERE state = 'open')").await
        };
        assert_eq!(
            scan(&["CVE-2026-1001"]).await,
            r#"["CVE-2026-1001"] not ["CVE-2026-9001"] open ["CVE-2026-1001"]"#
        );
        // The open finding follows the list that Defender reports now.
        assert_eq!(
            scan(&["CVE-2026-1001", "CVE-2026-1002"]).await,
            r#"["CVE-2026-1001", "CVE-2026-1002"] not ["CVE-2026-9001"] open ["CVE-2026-1001", "CVE-2026-1002"]"#
        );
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_details_of_a_new_resource_are_no_second_change() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let changes = "SELECT coalesce(string_agg(regexp_replace(to_id, '.*/', ''), ' '), '') \
             FROM ontology_link WHERE from_id LIKE 'change:inv:%'";
        azure.set(&["a", "b"], &["a", "b"]);
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, changes).await, "", "the first reading is recorded as a change");
        azure.set(&["a", "b", "c"], &["a", "b", "c"]);
        observer.run_fast_sync_once().await?;
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, changes).await, "c");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_scan_that_lost_most_resources_ends_no_finding() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a", "b", "c", "d", "e", "f"], &["a", "b", "c", "d", "e", "f"]);
        observer.run_sync_once().await?;
        query(
            &db.config,
            "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
               SELECT 'azure-policy.example', id, 'medium', 'open', '{\"source_provider\":\"azure_policy\"}', NOW() \
               FROM ontology_resource WHERE id LIKE '%/a'; \
             UPDATE ontology_resource SET updated_at = NOW() - INTERVAL '1 hour'",
        )
        .await;
        let open = "SELECT count(*) FROM ontology_finding WHERE state = 'open'";
        azure.set(&["a"], &["a"]);
        observer.run_sync_once().await?;
        assert_eq!(accounts(&db).await, "a b c d e f");
        assert_eq!(cell(&db, open).await, "1");
        azure.set(&["a", "b", "c", "d", "e", "f"], &["a", "b", "c", "d", "e", "f"]);
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, open).await, "0");
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_change_is_unapproved_only_where_changes_are_approved() {
    with_temp_database(|db| async move {
        use super::super::delta_changes::{
            end_unauthorized_changes_without_change_management, persist_arg_delta_changes,
        };
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let change = |group: &str, minute: u32| {
            json!({ "changeTime": format!("2026-12-26T10:{minute:02}:00Z"), "changeType": "Delete",
                    "targetResourceId": format!("/subscriptions/sub-test/resourceGroups/{group}/providers/Microsoft.Compute/disks/d{minute}"),
                    "changedBy": "someone", "changes": {}, "subscriptionId": "sub-test", "resourceGroup": group })
        };
        let judged = "SELECT count(*) FROM unauthorized_change_finding";
        let open_alerts = "SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
             AND value->>'category' = 'unauthorized_change' AND value->>'state' = 'open'";
        let now = "2026-12-26T10:30:00Z";
        let clock: i64 = cell(&db, "SELECT floor(extract(epoch FROM now()))::bigint").await.parse()?;
        tell(&db, clock).await;
        persist_arg_delta_changes(&db.config, &[change("rg-test", 1)], 1, now, &Default::default()).await;
        assert_eq!(cell(&db, judged).await, "0", "no change request exists, so nobody approves changes");

        // The scope names a group whose name is the start of another one, and only an hour.
        let request = format!(
            "INSERT INTO change_request (change_id, change_model, state, risk_tier, target_scope, summary, requested_by, \
               planned_start_utc, planned_end_utc, rollback_ref, idempotency_key, evidence_digest) \
             VALUES ('c1', 'normal', 'approved', 'A1', '{}', 's', 'r', '2026-12-26T10:00:00Z', '2026-12-26T10:10:00Z', 'b', 'k', 'd')",
            super::super::to_neutral_id(GROUP)
        );
        query(&db.config, &request).await;
        let rows = [change("rg-test", 2), change("rg-test-2", 3), change("rg-test", 20)];
        persist_arg_delta_changes(&db.config, &rows, 2, now, &Default::default()).await;
        let groups = "SELECT string_agg(split_part(resource_id, '/', 3) || '/' || regexp_replace(resource_id, '.*/', ''), ' ' \
             ORDER BY resource_id) FROM unauthorized_change_finding";
        assert_eq!(cell(&db, groups).await, "rg-test-2/d3 rg-test/d20");
        tell(&db, clock + 400).await;
        assert_eq!(cell(&db, open_alerts).await, "1");
        end_unauthorized_changes_without_change_management(&db.config).await;
        assert_eq!(cell(&db, judged).await, "2", "judged findings stay");

        // What an earlier version reported without any change request ends.
        query(&db.config, "DELETE FROM change_request").await;
        end_unauthorized_changes_without_change_management(&db.config).await;
        assert_eq!(cell(&db, judged).await, "0");
        assert_eq!(cell(&db, open_alerts).await, "0");
        TestResult::Ok(())
    })
    .await;
}

/// One round of the worker that tells people about changes without a request.
async fn tell(db: &TempDb, now: i64) {
    let mut pg = fdai_http_runtime::pg_adapter::PgWireClient::connect(&db.config).await.unwrap_or_else(|err| panic!("{err}"));
    let told = crate::operational_alert_dispatcher::change_alerts::run(&mut pg, now).await;
    assert_eq!(told, Ok(()));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn changes_without_a_request_are_told_together_and_a_muted_one_stays_visible() {
    with_temp_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let clock: i64 = cell(&db, "SELECT floor(extract(epoch FROM now()))::bigint").await.parse()?;
        let find = |from: i64, count: i64, at: i64| {
            format!("INSERT INTO unauthorized_change_finding (finding_id, resource_id, actor_principal, source_feed, severity, detected_at_utc) \
                     SELECT 'f' || n, 'scope/group/vm-' || n, 'someone', 'azure_inventory_observer', 'high', to_timestamp({at}) \
                     FROM generate_series({from}, {}) n", from + count - 1)
        };
        let alerts = "SELECT COALESCE(string_agg(concat_ws('|', value->>'vector', value->>'observation', value->>'state', value->>'notification'), ' / ' \
             ORDER BY value->>'resource'), '') FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        let choose = |mode: &str| {
            format!("INSERT INTO state_kv (key, value, updated_at) VALUES ('settings:change-alerts:v1', '{{\"mode\": \"{mode}\"}}', now()) \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value")
        };
        // What was found before the first round is old news.
        query(&db.config, &find(1000, 5, clock - 50)).await;
        tell(&db, clock).await;

        // A burst waits until it is complete, then leaves as one message.
        query(&db.config, &find(1, 40, clock + 60)).await;
        tell(&db, clock + 120).await;
        assert_eq!(cell(&db, alerts).await, "");
        query(&db.config, &find(41, 20, clock + 200)).await;
        tell(&db, clock + 400).await;
        let first = cell(&db, alerts).await;
        assert!(first.starts_with("60 changes without an approved change request|60 new: vm-") && first.ends_with(" and 55 more|open|together"), "{first}");

        // The next message comes an hour later and counts what nobody has looked at.
        query(&db.config, &find(61, 2, clock + 900)).await;
        tell(&db, clock + 1500).await;
        assert_eq!(cell(&db, alerts).await, first);
        tell(&db, clock + 4100).await;
        assert_eq!(cell(&db, alerts).await, "62 changes without an approved change request|2 new: vm-62, vm-61|open|together");

        // Muted: the record goes on and says so. A confirmed alert opens again for new changes only.
        query(&db.config, &choose("off")).await;
        query(&db.config, "UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%'").await;
        query(&db.config, &find(63, 1, clock + 5000)).await;
        tell(&db, clock + 5100).await;
        assert_eq!(cell(&db, alerts).await, "1 change without an approved change request|1 new: vm-63|open|muted");
        assert_eq!(cell(&db, "SELECT count(*) FROM unauthorized_change_finding").await, "68", "detection never stops");

        // One by one, but never many at once. What was muted does not come back.
        query(&db.config, &choose("instant")).await;
        query(&db.config, &find(64, 2, clock + 6000)).await;
        tell(&db, clock + 6100).await;
        let single = cell(&db, alerts).await;
        assert_eq!(single.matches("Unauthorized ARM change detected|").count(), 2, "{single}");
        assert_eq!(single.matches(" / ").count(), 2, "{single}");
        query(&db.config, "DELETE FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await;
        query(&db.config, &find(66, 30, clock + 7000)).await;
        tell(&db, clock + 7400).await;
        assert!(cell(&db, alerts).await.starts_with("30 changes without"));
        TestResult::Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_part_moves_from_the_group_to_its_parent_and_stays_there() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        let observer = db.observer(&azure.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let holders = "SELECT string_agg(split_part(from_id, '/', -1), ' ' ORDER BY from_id) \
             FROM ontology_link WHERE link_type = 'contains' AND to_id LIKE '%/parts/p'";

        // The parent is not known yet, so the group holds the part.
        azure.set(&["a/parts/p"], &["a/parts/p"]);
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, holders).await, "rg-test");

        azure.set(&["a", "a/parts/p"], &["a", "a/parts/p"]);
        for _ in 0..2 {
            observer.run_sync_once().await?;
            assert_eq!(cell(&db, holders).await, "a");
            observer.run_fast_sync_once().await?;
            assert_eq!(cell(&db, holders).await, "a");
        }
        let group = "SELECT count(*) FROM ontology_link WHERE link_type = 'contains' AND to_id LIKE '%/storageaccounts/a'";
        assert_eq!(cell(&db, group).await, "1");
        TestResult::Ok(())
    })
    .await;
}

/// The row of a version that did not read a setting yet gets it, and the history of changes stays empty.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_setting_that_a_new_version_reads_fills_the_row_without_a_change() {
    with_temp_database(|db| async move {
        let azure = Azure::default();
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        azure.set(&["a"], &["a"]);
        db.observer(&azure.serve().await).await.run_sync_once().await?;
        let account = "id LIKE '%/storageaccounts/a' AND object_type = 'Resource'";
        let settings = format!("SELECT coalesce(properties#>>'{{properties,properties,fdaiObservedSettings}}', '') FROM ontology_resource WHERE {account}");
        let changes = "SELECT count(*)::text FROM ontology_resource WHERE properties::text LIKE '%inventory.delta%'";
        let read = cell(&db, &settings).await;
        assert!(read.contains("blob_soft_delete_enabled"), "{read}");
        let before = cell(&db, changes).await;
        let older = |state: &str| format!(
            "UPDATE ontology_resource SET properties = jsonb_set(jsonb_set(properties #- '{{properties,properties,fdaiObservedSettings}}', \
             '{{properties,_raw_props_sha256}}', '\"older\"'), '{{properties,properties,provisioningState}}', '\"{state}\"') WHERE {account}"
        );
        query(&db.config, &older("Succeeded")).await;
        db.observer(&azure.serve().await).await.run_sync_once().await?;
        assert_eq!(cell(&db, &settings).await, read);
        assert_eq!(cell(&db, changes).await, before);
        // The same gap together with a real difference is a change.
        query(&db.config, &older("Updating")).await;
        db.observer(&azure.serve().await).await.run_sync_once().await?;
        assert_ne!(cell(&db, changes).await, before);
        Ok(())
    })
    .await;
}
