// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks that every graph write uses declared types and connects what the link type declares.
#![allow(clippy::expect_used, clippy::panic)]

use crate::aks_persistence::{build_upsert_k8s_lifecycle_sql, K8sLifecycleObservationRecord};
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;
use crate::realtime_event_ingress::{build_ingress_change_node_sql, IngressPushEvent};
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::serde_json::{self, json};
use std::collections::BTreeSet;
use std::path::Path;

/// Links whose ends have other types than the link type declares.
pub(crate) const WRONG_ENDS: &str = "SELECT count(*)::text FROM ontology_link l \
    JOIN ontology_link_type t ON t.name = l.link_type \
    JOIN ontology_resource a ON a.id = l.from_id JOIN ontology_resource b ON b.id = l.to_id \
    WHERE a.object_type <> t.from_type OR b.object_type <> t.to_type";

const RULE: &str = "object-storage.https-only.required";
/// The type, the policy, the property, the fix and the signal of that rule.
const RULE_LINKS: &str = "applies_to object-storage, \
    evaluates property.object-storage.enable_https_traffic_only, \
    implemented_by_policy policies/object_storage/https_only_required.rego, \
    remediates remediate.set-tls-policy, triggered_by resource.configuration.observed";

async fn links(db: &TestDatabase, from: &str) -> String {
    db.scalar(&format!(
        "SELECT coalesce(string_agg(link_type || ' ' || to_id, ', ' ORDER BY link_type, to_id), '') \
         FROM ontology_link WHERE from_id = '{from}'"
    ))
    .await
}

fn pod(event: &str, node: &str) -> String {
    build_upsert_k8s_lifecycle_sql(&K8sLifecycleObservationRecord {
        observation_id: format!("obs-{event}-{node}"),
        cluster_ref: String::from("aks1"),
        namespace: String::from("web"),
        workload_ref: String::from("aks1/web/pod-1"),
        node_ref: String::from(node),
        event_kind: String::from(event),
        observed_at_iso: String::from("2026-12-26T00:00:00Z"),
        payload_json: String::from("{}"),
    })
    .expect("statement")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn observations_become_links_that_the_catalog_declares() {
    with_test_database(|db| async move {
        let root = resolve_repo_root();
        let (receipt, _) = synchronize(&root, &db.cfg, false).await.expect("sync");
        assert_eq!(receipt.failures, Vec::<String>::new());
        db.query(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('s/aks1', 'Resource', '{\"type\":\"kubernetes-cluster\",\"name\":\"aks1\"}'), \
               ('s/node-a', 'Resource', '{\"type\":\"kubernetes.node\"}'), \
               ('s/node-b', 'Resource', '{\"type\":\"kubernetes.node\"}')",
        )
        .await;

        db.query(&pod("Scheduled", "s/node-a")).await;
        assert_eq!(links(&db, "aks1/web/pod-1").await, "workload_runs_on s/aks1, workload_runs_on s/node-a");
        db.query(&pod("BackOff", "")).await;
        assert_eq!(links(&db, "aks1/web/pod-1").await, "workload_runs_on s/aks1, workload_runs_on s/node-a");
        db.query(&pod("Scheduled", "s/node-b")).await;
        assert_eq!(links(&db, "aks1/web/pod-1").await, "workload_runs_on s/aks1, workload_runs_on s/node-b");
        db.query(&pod("Deleted", "")).await;
        assert_eq!(links(&db, "aks1/web/pod-1").await, "");

        let event: IngressPushEvent = serde_json::from_value(json!({
            "event_id": "Ev-1", "source_kind": "eventgrid", "subscription_id": "s",
            "resource_id": "s/aks1", "event_kind": "write"
        }))
        .expect("event");
        for _ in 0..2 {
            let (node, link) = build_ingress_change_node_sql(&event, "s/aks1", "2026-12-26T00:00:00Z", "high");
            db.query(&node).await;
            db.query(&link).await;
        }
        assert_eq!(links(&db, "chg-ingress:ev-1").await, "change_targets_resource s/aks1");
        assert_eq!(db.scalar(WRONG_ENDS).await, "0");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn rules_reach_resources_and_links_of_an_older_release_are_repaired() {
    with_test_database(|db| async move {
        let root = resolve_repo_root();
        synchronize(&root, &db.cfg, false).await.expect("sync");
        // The rule, its type, and the class of that type.
        assert_eq!(links(&db, RULE).await, RULE_LINKS);
        assert_ne!(links(&db, "object-storage").await, "");

        db.query(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('s/st1', 'Resource', '{\"type\":\"object-storage\"}'), \
               ('doc:1', 'EvidenceArtifact', '{}'), ('hyp:1', 'CausalHypothesis', '{}'), \
               ('retired.type', 'ResourceType', '{}'); \
             INSERT INTO ontology_link (link_type, from_id, to_id) VALUES \
               ('depends_on', 'doc:1', 's/st1'), ('evidence_supports_hypothesis', 's/st1', 'hyp:1'), \
               ('resource_classified_as', 's/st1', 'retired.type'), \
               ('applies_to', 'object-storage.https-only.required', 'retired.type'); \
             UPDATE state_kv SET value = jsonb_set(value, '{catalog_digest}', '\"sha256:old\"') \
               WHERE key = 'catalog-sync:repository'",
        )
        .await;
        assert_ne!(db.scalar(WRONG_ENDS).await, "0");
        let (receipt, written) = synchronize(&root, &db.cfg, false).await.expect("sync");
        assert!(written);
        assert_eq!(receipt.failures, Vec::<String>::new());
        assert_eq!(db.scalar(WRONG_ENDS).await, "0");
        assert_eq!(links(&db, "doc:1").await, "evidence_concerns_resource s/st1");
        assert_eq!(links(&db, "s/st1").await, "");
        assert_eq!(links(&db, RULE).await, RULE_LINKS);
        assert!(!synchronize(&root, &db.cfg, false).await.expect("sync").1, "a rerun writes nothing");

        // The observer classifies what it finds, once, and corrects a changed type.
        let count = crate::catalog_types::count_unclassified_sql("true");
        let classify = crate::catalog_types::classify_sql("true");
        assert_eq!(db.scalar(&count).await, "1");
        db.query(&classify).await;
        assert_eq!(links(&db, "s/st1").await, "resource_classified_as object-storage");
        assert_eq!(db.scalar(&count).await, "0");
        db.query("UPDATE ontology_resource SET properties = '{\"type\":\"disk\"}' WHERE id = 's/st1'").await;
        db.query(&classify).await;
        assert_eq!(links(&db, "s/st1").await, "resource_classified_as disk");
        let unpinned = "SELECT count(*)::text FROM ontology_link WHERE type_version IS NULL \
             AND link_type IN ('applies_to', 'resource_classified_as')";
        assert_eq!(db.scalar(unpinned).await, "0");
    })
    .await;
}

/// An installation that an earlier release filled holds actions that no catalog has any more.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_action_that_left_the_catalog_is_kept_and_marked() {
    with_test_database(|db| async move {
        let root = resolve_repo_root();
        let (receipt, _) = synchronize(&root, &db.cfg, false).await.expect("sync");
        let actions = "SELECT count(*)::text FROM ontology_resource \
            WHERE object_type = 'ActionType' AND NOT properties ? 'retired'";
        assert_eq!(db.scalar(actions).await, receipt.action_types_count.to_string());

        db.query(&format!(
            "DELETE FROM ontology_resource WHERE id = 'ops.start-vm'; \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('ops.old-action', 'ActionType', '{{\"id\":\"ops.old-action\"}}'); \
             INSERT INTO ontology_link (link_type, from_id, to_id) VALUES ('remediates', '{RULE}', 'ops.old-action'); \
             UPDATE ontology_resource SET properties = properties || '{{\"retired\":true}}' WHERE id = 'ops.scale-in'"
        ))
        .await;
        let (receipt, written) = synchronize(&root, &db.cfg, false).await.expect("sync");
        assert!(written, "a missing action is noticed without a new catalog");
        assert_eq!(receipt.failures, Vec::<String>::new());
        assert_eq!(db.scalar(actions).await, receipt.action_types_count.to_string());
        let retired = "SELECT string_agg(id, ',') FROM ontology_resource WHERE properties ? 'retired'";
        assert_eq!(db.scalar(retired).await, "ops.old-action");
        let link = "SELECT string_agg(to_id, ',') FROM ontology_link WHERE properties ? 'retired'";
        assert_eq!(db.scalar(link).await, "ops.old-action");
        assert!(!synchronize(&root, &db.cfg, false).await.expect("sync").1, "a rerun writes nothing");
    })
    .await;
}

fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).expect("source folder").flatten() {
        let path = entry.path();
        let name = path.to_string_lossy().into_owned();
        if path.is_dir() {
            sources(&path, found);
        } else if name.ends_with(".rs") && !name.contains("test") {
            let text = std::fs::read_to_string(&path).expect("source file");
            found.push((name, text.split("#[cfg(test)]").next().unwrap_or_default().to_string()));
        }
    }
}

fn declared(root: &Path, folder: &str) -> BTreeSet<String> {
    std::fs::read_dir(root.join("rule-catalog/vocabulary").join(folder))
        .expect("vocabulary")
        .flatten()
        .filter_map(|entry| Some(entry.path().file_stem()?.to_string_lossy().into_owned()))
        .collect()
}

/// PostgreSQL refuses a row whose type is not declared, so such a statement never stores anything.
#[test]
fn every_written_type_is_declared() {
    let root = resolve_repo_root();
    let mut files = Vec::new();
    for dir in ["services_rs/core-control-plane/src", "console_rs/src"] {
        sources(&root.join(dir), &mut files);
    }
    let mut checked = 0;
    for (table, folder) in [("ontology_link ", "link-types"), ("ontology_resource ", "object-types")] {
        let names = declared(&root, folder);
        for (file, text) in &files {
            for statement in text.split(&format!("INSERT INTO {table}")).skip(1) {
                let statement = statement.split("ON CONFLICT").next().unwrap_or_default();
                // The first literal that looks like a type name.
                let name = statement.split('\'').skip(1).step_by(2).find(|literal| {
                    !literal.is_empty() && literal.chars().all(|c| c.is_ascii_alphabetic() || c == '_')
                        && literal.starts_with(|c: char| c.is_ascii_uppercase()) == (folder == "object-types")
                });
                if let Some(name) = name {
                    assert!(names.contains(name), "{file} writes the undeclared type {name}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked >= 8, "only {checked} statements were recognized");
}
