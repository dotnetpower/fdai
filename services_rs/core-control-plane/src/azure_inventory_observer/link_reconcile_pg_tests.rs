// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests for a first installation, for the repair of an older database, and
//! for the links between resources.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database, TempDb, RESOURCE_GROUPS};
use super::super::tests::{mock_arm, TestResult};
use super::super::AzureInventoryObserverState;
use super::super::{json, Value};
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;
use fdai_http_runtime::axum;
use std::sync::{Arc, Mutex};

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

/// What the fake Resource Graph holds; tests change it between cycles.
#[derive(Clone, Default)]
struct Graph(Arc<Mutex<(Vec<Value>, bool)>>);

impl Graph {
    fn set(&self, rows: Vec<Value>, truncated: bool) {
        *self.0.lock().expect("graph") = (rows, truncated);
    }

    /// Answers each query with the rows of the table that it reads.
    fn answer(&self, body: &str) -> String {
        let (rows, truncated) = self.0.lock().expect("graph").clone();
        let table = |row: &Value| match row["type"].as_str().unwrap_or("") {
            t if t.starts_with("microsoft.resources/") => "ResourceContainers ",
            t if t.starts_with("microsoft.authorization/") => "AuthorizationResources | where",
            _ => "Resources | project",
        };
        let data: Vec<Value> = rows
            .into_iter()
            .filter(|row| !is_inherited(row))
            .filter(|row| {
                let marker = table(row);
                body.contains(&format!("\"{marker}")) || body.contains(&format!("\\n{marker}"))
            })
            .collect();
        let truncated = truncated && body.contains("\"Resources | project");
        json!({ "data": data, "resultTruncated": truncated.to_string() }).to_string()
    }

    async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let graph = self.clone();
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: String| {
            let reply = if uri.path().contains("ResourceGraph") {
                graph.answer(&body)
            } else if uri.path().ends_with("/roleAssignments") {
                let mut rows = graph.0.lock().expect("graph").0.clone();
                rows.retain(is_inherited);
                json!({ "value": rows }).to_string()
            } else {
                String::from(r#"{"value":[]}"#)
            };
            async move { reply }
        });
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }
}

/// Whether the row is an assignment above the subscription, which Resource Graph leaves out.
fn is_inherited(row: &Value) -> bool {
    row["type"] == "Microsoft.Authorization/roleAssignments"
        && row["id"].as_str().is_some_and(|id| id.starts_with("/providers/"))
}

fn arm(provider: &str, name: &str) -> String {
    format!("/subscriptions/sub-test/resourceGroups/rg-test/providers/{provider}/{name}")
}

fn resource(provider: &str, name: &str, properties: Value) -> Value {
    json!({ "id": arm(provider, name), "name": name, "type": provider.to_ascii_lowercase(),
            "location": "example-region", "subscriptionId": "sub-test", "resourceGroup": "rg-test",
            "properties": properties })
}

const IDENTITY: &str = "Microsoft.ManagedIdentity/userAssignedIdentities";
const VAULT: &str = "Microsoft.KeyVault/vaults";

/// A workload with an identity that holds a role on a vault, a registry, and one environment value.
fn workload(env_value: &str) -> Vec<Value> {
    let mut app = resource(
        "Microsoft.App/containerApps",
        "app1",
        json!({
            "configuration": { "registries": [{ "server": "acr1.azurecr.io" }] },
            "template": { "containers": [{ "env": [{ "name": "X", "value": env_value }] }] }
        }),
    );
    app["identity"] = json!({ "type": "UserAssigned", "userAssignedIdentities": { (arm(IDENTITY, "id1")): {} } });
    vec![
        json!({ "id": "/subscriptions/sub-test/resourceGroups/rg-test", "name": "rg-test",
                "type": "microsoft.resources/subscriptions/resourcegroups", "location": "example-region",
                "subscriptionId": "sub-test", "properties": { "provisioningState": "Succeeded" } }),
        app,
        resource("Microsoft.ContainerRegistry/registries", "acr1", json!({ "loginServer": "acr1.azurecr.io" })),
        resource(VAULT, "kv1", json!({ "vaultUri": "https://kv1.vault.azure.net/" })),
        resource(
            "Microsoft.Authorization/roleAssignments",
            "ra1",
            json!({ "principalId": "principal-1", "scope": arm(VAULT, "kv1") }),
        ),
        resource(IDENTITY, "id1", json!({ "principalId": "principal-1" })),
    ]
}

/// Links between resources by name; `*` marks the ones from a relationship mapping.
async fn semantic_links(db: &TempDb) -> Vec<String> {
    query(
        &db.config,
        "SELECT regexp_replace(from_id, '.*/', '') || ' ' || link_type || ' ' || \
                regexp_replace(to_id, '.*/', '') || \
                CASE WHEN jsonb_exists(properties, 'mapping_id') THEN ' *' ELSE '' END \
         FROM ontology_link WHERE link_type NOT IN ('contains', 'change_targets_resource', 'resource_classified_as') \
           AND from_id IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource') ORDER BY 1",
    )
    .await
    .into_iter()
    .map(|row| row[0].clone())
    .collect()
}

async fn last_cycle(db: &TempDb, field: &str) -> String {
    cell(
        db,
        &format!(
            "SELECT value->>'{field}' FROM state_kv WHERE key = '{}'",
            super::super::OBSERVER_STATUS_KV_KEY
        ),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_unchanged_subscription_counts_as_read() {
    with_temp_database(|db| async move {
        let graph = Graph::default();
        let observer = db.observer(&graph.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        graph.set(workload(VAULT_URL), false);
        observer.run_sync_once().await?;
        // The scan is a day old, and an earlier one also read a subscription that is gone since.
        let age = "UPDATE state_kv SET value = jsonb_set(value, '{scopes_read}', '{\"scope-gone\": 7}'::jsonb || \
                     (SELECT jsonb_object_agg(scope, val::bigint - 86400000) \
                      FROM jsonb_each_text(value->'scopes_read') r(scope, val))) \
                   WHERE key = 'inventory-observer:latest-status'";
        let recent = "SELECT string_agg((scope = 'scope-gone')::text || ' ' || \
                        (val::bigint > extract(epoch FROM now()) * 1000 - 600000)::text, ', ' ORDER BY val::bigint) \
                      FROM state_kv, jsonb_each_text(value->'scopes_read') r(scope, val) \
                      WHERE state_kv.key = 'inventory-observer:latest-status'";
        query(&db.config, age).await;
        assert_eq!(cell(&db, recent).await, "true false, false false");
        observer.run_sync_once().await?;
        assert_eq!(last_cycle(&db, "delta_total").await, "0");
        assert_eq!(cell(&db, recent).await, "true false, false true");

        // A listing that broke off does not show which subscriptions it covers.
        query(&db.config, age).await;
        graph.set(workload(VAULT_URL), true);
        observer.run_sync_once().await?;
        assert_eq!(last_cycle(&db, "resources_complete").await, "false");
        assert_eq!(cell(&db, recent).await, "true false, false false");
        TestResult::Ok(())
    })
    .await;
}

const VAULT_URL: &str = "https://kv1.vault.azure.net/";
const ALL_LINKS: [&str; 5] = [
    "app1 depends_on acr1 *",
    "app1 depends_on id1",
    "app1 depends_on kv1 *",
    "ra1 attached_to id1 *",
    "ra1 authorization_targets kv1",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn resource_links_follow_the_observed_resources() {
    with_temp_database(|db| async move {
        let graph = Graph::default();
        let observer = db.observer(&graph.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;

        // First installation: the path workload -> identity <- role assignment -> vault exists.
        graph.set(workload(VAULT_URL), false);
        observer.run_sync_once().await?;
        assert_eq!(semantic_links(&db).await, ALL_LINKS);
        assert_eq!(last_cycle(&db, "links_mapped_count").await, "3");
        let unpinned = "SELECT count(*) FROM ontology_link \
             WHERE type_version IS NULL AND link_type <> 'change_targets_resource'";
        assert_eq!(cell(&db, unpinned).await, "0");
        // Each resource of a declared type is linked to that type, and nothing breaks a link type.
        let classified = "SELECT count(*) || ':' || count(*) FILTER (WHERE EXISTS (SELECT 1 FROM ontology_link l \
             WHERE l.from_id = r.id AND l.to_id = t.id AND l.link_type = 'resource_classified_as')) \
             FROM ontology_resource r JOIN ontology_resource t \
               ON t.id = r.properties->>'type' AND t.object_type = 'ResourceType' \
             WHERE r.object_type = 'Resource'";
        let all = cell(&db, classified).await;
        let (typed, linked) = all.split_once(':').expect("two counts");
        assert!(typed == linked && typed != "0", "not classified: {all}");
        assert_eq!(cell(&db, crate::ontology_writes_pg_tests::WRONG_ENDS).await, "0");
        let changes = "SELECT count(*) FROM ontology_resource c WHERE c.object_type = 'Change' AND NOT EXISTS \
             (SELECT 1 FROM ontology_link l WHERE l.from_id = c.id AND l.link_type = 'change_targets_resource')";
        assert_eq!(cell(&db, changes).await, "0");

        observer.run_sync_once().await?;
        assert_eq!(last_cycle(&db, "links_upserted_count").await, "0", "a rerun writes nothing");
        assert_eq!(last_cycle(&db, "links_removed_count").await, "0");

        // An older database lacks the mapped links and keeps one that no resource shows any more.
        query(
            &db.config,
            "DELETE FROM ontology_link WHERE jsonb_exists(properties, 'mapping_id'); \
             INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
               SELECT 'routes_to', a.id, b.id, '{}' FROM ontology_resource a, ontology_resource b \
               WHERE a.id LIKE '%/kv1' AND b.id LIKE '%/acr1'",
        )
        .await;
        observer.run_fast_sync_once().await?;
        assert_eq!(semantic_links(&db).await.len(), 3, "the fast lane decides nothing");
        observer.run_sync_once().await?;
        assert_eq!(semantic_links(&db).await, ALL_LINKS);

        // A truncated result proves nothing about a link that depends on other resources.
        graph.set(workload("changed"), true);
        observer.run_sync_once().await?;
        assert_eq!(semantic_links(&db).await, ALL_LINKS);

        // A resource that is out of sight, but not deleted, keeps its links.
        let mut without_identity = workload(VAULT_URL);
        without_identity.pop();
        graph.set(without_identity, false);
        observer.run_sync_once().await?;
        assert_eq!(semantic_links(&db).await, ALL_LINKS);

        // The workload stops using the vault. Its settings are now too large to store.
        graph.set(workload(&"x".repeat(70_000)), false);
        observer.run_sync_once().await?;
        let left: Vec<&str> = ALL_LINKS.into_iter().filter(|l| *l != "app1 depends_on kv1 *").collect();
        assert_eq!(semantic_links(&db).await, left);
        let open_edges = "SELECT count(*) FILTER (WHERE valid_to IS NULL) || '/' || count(*) \
             FROM ontology_topology_bitemporal \
             WHERE source_ref LIKE '%/app1' AND target_ref LIKE '%/kv1'";
        let open = cell(&db, open_edges).await;
        assert!(open.starts_with("0/") && open != "0/0", "history is not closed: {open}");

        // An assignment on a management group reaches the subscription until Azure drops it.
        let mut with_inherited = workload("none");
        with_inherited.push(json!({
            "id": "/providers/Microsoft.Management/managementGroups/mg/providers/Microsoft.Authorization/roleAssignments/ra2",
            "name": "ra2", "type": "Microsoft.Authorization/roleAssignments",
            "properties": { "principalId": "principal-1", "scope": "/providers/Microsoft.Management/managementGroups/mg" }
        }));
        graph.set(with_inherited, false);
        observer.run_sync_once().await?;
        let stored = semantic_links(&db).await;
        assert!(stored.iter().any(|l| l == "ra2 attached_to id1 *"), "{stored:?}");
        graph.set(workload("none"), false);
        query(&db.config, "UPDATE ontology_resource SET updated_at = NOW() - INTERVAL '1 hour'").await;
        observer.run_sync_once().await?;
        assert_eq!(semantic_links(&db).await, left);
        TestResult::Ok(())
    })
    .await;
}

/// A network that is peered with one of another subscription, a cluster with node pools, a machine with
/// an extension, a resource too large to store, and a role definition that belongs to no subscription.
fn estate(peering: &str, pools: &[&str], with_parts: bool) -> Vec<Value> {
    let remote = "/subscriptions/sub-other/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/hub";
    let pools: Vec<Value> = pools
        .iter()
        .map(|name| json!({ "name": name, "availabilityZones": ["1"], "powerState": { "code": "Running" } }))
        .collect();
    let mut rows = vec![
        json!({ "id": "/subscriptions/sub-test", "name": "test", "type": "microsoft.resources/subscriptions",
                "subscriptionId": "sub-test", "properties": { "state": "Enabled" } }),
        workload("").swap_remove(0),
        resource("Microsoft.Network/virtualNetworks", "net1", json!({ "virtualNetworkPeerings": [
            { "properties": { "peeringState": peering, "remoteVirtualNetwork": { "id": remote } } }] })),
        resource("Microsoft.ContainerService/managedClusters", "aks1", json!({ "agentPoolProfiles": pools })),
        resource("Microsoft.Compute/virtualMachines", "vm1", json!({ "vmId": "1" })),
        resource("Microsoft.App/containerApps", "large1", json!({ "text": "x".repeat(70_000) })),
    ];
    if with_parts {
        rows.push(resource("Microsoft.Compute/virtualMachines/extensions", "e1", json!({ "publisher": "p" })));
        let id = arm("Microsoft.Compute/virtualMachines", "vm1/extensions/e1");
        rows.last_mut().expect("extension")["id"] = json!(id);
        rows.push(json!({ "id": "/providers/Microsoft.Authorization/RoleDefinitions/role1", "name": "role1",
            "type": "microsoft.authorization/roledefinitions", "properties": { "roleName": "Example" } }));
    }
    rows
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_real_changes_are_recorded_and_ended_parts_go() {
    with_temp_database(|db| async move {
        let graph = Graph::default();
        let observer = db.observer(&graph.serve().await).await;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let remote = super::super::to_neutral_id(
            "/subscriptions/sub-other/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/hub",
        );
        let add_remote = format!(
            "INSERT INTO ontology_resource (id, object_type, properties) \
             VALUES ('{remote}', 'Resource', '{{\"type\":\"network.vnet\"}}')"
        );
        query(&db.config, &add_remote).await;
        let changes = "SELECT coalesce(string_agg(regexp_replace(l.to_id, '.*/', ''), ' ' ORDER BY regexp_replace(l.to_id, '.*/', '')), '') \
             FROM ontology_link l WHERE l.from_id LIKE 'change:inv:%'";
        let parts = "SELECT coalesce(string_agg(regexp_replace(id, '.*/', ''), ' ' ORDER BY regexp_replace(id, '.*/', '')), '') \
             FROM ontology_resource WHERE id ~ '/(extensions|agentpools|roledefinitions)/' AND object_type = 'Resource'";

        // What was there before the first scan is no change, and the second scan finds nothing new.
        graph.set(estate("Connected", &["pool1", "pool2"], true), false);
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, parts).await, "e1 pool1 pool2 role1");
        assert_eq!(cell(&db, changes).await, "");
        observer.run_sync_once().await?;
        assert_eq!(last_cycle(&db, "delta_total").await, "0");
        let of_pool = "SELECT string_agg(split_part(reverse(split_part(reverse(from_id), '/', 1)), '/', 1), ' ') \
             FROM ontology_link WHERE to_id LIKE '%/pool1' AND link_type = 'contains'";
        assert_eq!(cell(&db, of_pool).await, "aks1");

        // A scan of one resource group never returns a role definition, so none has ended.
        let limited = "INSERT INTO state_kv (key, value) VALUES ('settings:onboarding:azure-scope:v1', \
               '{\"scopes\":[{\"subscriptionId\":\"sub-test\",\"mode\":\"resourceGroups\",\"resourceGroups\":[\"rg-test\"]}]}')";
        query(&db.config, limited).await;
        query(&db.config, "UPDATE ontology_resource SET updated_at = NOW() - INTERVAL '1 hour'").await;
        let mut without_role = estate("Connected", &["pool1", "pool2"], true);
        without_role.pop();
        graph.set(without_role, false);
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, parts).await, "e1 pool1 pool2 role1");
        query(&db.config, "DELETE FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1'").await;

        // Resource Graph no longer returns them, and the other side of the peering is gone.
        let peering = "SELECT (SELECT count(*) FROM ontology_link WHERE link_type = 'peered_with') || ' ' || \
             (SELECT count(*) FROM ontology_topology_bitemporal WHERE relation_type = 'peered_with' AND valid_to IS NULL)";
        // An earlier scan also covered the other subscription.
        let connect = format!(
            "INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
               SELECT 'peered_with', id, '{remote}', '{{}}' FROM ontology_resource WHERE id LIKE '%/net1'; \
             INSERT INTO ontology_topology_bitemporal (subscription_id, source_ref, relation_type, target_ref, weight, \
                 graph_generation, valid_from) \
               SELECT split_part(id, '/', 1), id, 'peered_with', '{remote}', 1, 1, NOW() FROM ontology_resource \
               WHERE id LIKE '%/net1'"
        );
        query(&db.config, &connect).await;
        assert_eq!(cell(&db, peering).await, "1 1");
        query(&db.config, "UPDATE ontology_resource SET updated_at = NOW() - INTERVAL '1 hour'").await;
        graph.set(estate("Disconnected", &["pool1"], false), false);
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, parts).await, "pool1");
        assert_eq!(cell(&db, peering).await, "0 0");
        assert_eq!(cell(&db, changes).await, "aks1 net1");

        // An earlier version left the edge of a deleted network of another subscription open.
        let reopen = "UPDATE ontology_topology_bitemporal SET valid_to = NULL WHERE relation_type = 'peered_with'";
        query(&db.config, reopen).await;
        observer.run_sync_once().await?;
        assert_eq!(cell(&db, peering).await, "0 0");
        TestResult::Ok(())
    })
    .await;
}
