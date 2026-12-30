// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stores the Kubernetes objects of the snapshots that cluster observers delivered.
//!
//! The connector gateway keeps the newest accepted snapshot of each cluster. The deep lane turns it
//! into resources under the cluster, so the inventory writer stays the only one that writes them. A
//! snapshot is always complete, so an object that is missing from it no longer exists.
#![deny(clippy::all)]

use super::link_reconcile::CatalogPins;
use super::{json, pg_quote_literal, PgWireClient, Value};
use crate::aks_outbound_connector::SNAPSHOT_PREFIX;
use fdai_contracts::aks_outbound_connector::{InventorySnapshotResource, InventorySnapshotSubmission};
use fdai_http_runtime::serde_json;
use std::collections::HashMap;

/// The resource types that only a cluster observer reads. Azure never lists one of them.
pub(super) const TYPE_PREFIX: &str = "kubernetes.";
/// An observer reports every five minutes. The objects of one that stopped, or that may no longer
/// deliver, are unknown after this time, and the next snapshot brings them back.
const MAX_AGE_HOURS: u32 = 24;
const NAMESPACE: &str = "namespace";
const CLUSTER_WIDE: [&str; 5] = [NAMESPACE, "node", "persistent-volume", "ingress-class", "storage-class"];
const NAMESPACED: [&str; 17] = [
    "pod", "service", "endpoints", "persistent-volume-claim", "resource-quota", "limit-range",
    "endpoint-slice", "job", "cron-job", "deployment", "replica-set", "daemon-set", "stateful-set",
    "horizontal-pod-autoscaler", "pod-disruption-budget", "ingress", "network-policy",
];

/// `CronJob` is `cron-job` in the resource type vocabulary.
fn type_of(kind: &str) -> Option<String> {
    let mut name = String::new();
    for letter in kind.chars() {
        if letter.is_ascii_uppercase() && !name.is_empty() {
            name.push('-');
        }
        name.push(letter.to_ascii_lowercase());
    }
    let known = NAMESPACED.contains(&name.as_str()) || CLUSTER_WIDE.contains(&name.as_str());
    known.then_some(name)
}

/// `{id, parent, envelope}` of every object. The resource version is left out, because it moves with
/// every status report of a node or a pod.
fn project(cluster_id: &str, location: &str, objects: &[InventorySnapshotResource]) -> Vec<Value> {
    let known: Vec<(String, &InventorySnapshotResource)> =
        objects.iter().filter_map(|object| Some((type_of(&object.kind)?, object))).collect();
    let id = |kind: &str, object: &InventorySnapshotResource| {
        format!("{cluster_id}/kubernetes/{kind}/{}", object.resource_uid.trim().to_ascii_lowercase())
    };
    let namespaces: HashMap<&str, String> = known
        .iter()
        .filter(|(kind, _)| kind == NAMESPACE)
        .map(|(kind, object)| (object.name.as_str(), id(kind, object)))
        .collect();
    known
        .iter()
        .map(|(kind, object)| {
            let id = id(kind, object);
            // An observer without access to namespaces still names them.
            let parent = Some(object.namespace.as_str())
                .filter(|_| NAMESPACED.contains(&kind.as_str()))
                .and_then(|name| namespaces.get(name).map(String::as_str))
                .unwrap_or(cluster_id);
            let mut envelope = json!({
                "id": id,
                "name": object.name,
                "type": format!("{TYPE_PREFIX}{kind}"),
                "location": location,
                "parent_id": parent,
                "properties": {
                    "name": object.name,
                    "kind": object.kind,
                    "location": location,
                    "region": location,
                    "parent_id": parent,
                    "providerType": format!("{}/{}", object.api_version, object.kind),
                    "namespace": object.namespace,
                    "cluster_id": cluster_id,
                    "uid": object.resource_uid,
                }
            });
            if !object.images.is_empty() {
                envelope["properties"]["images"] = json!(object.images);
            }
            if !object.init_images.is_empty() {
                envelope["properties"]["initImages"] = json!(object.init_images);
            }
            json!({ "id": id, "parent": parent, "envelope": envelope })
        })
        .collect()
}

/// Brings the stored objects of every cluster to its newest snapshot, and removes the objects that no
/// recent snapshot of one known cluster describes. Returns how many clusters were written.
pub(super) async fn store_snapshots(client: &mut PgWireClient, pins: &CatalogPins) -> Result<usize, String> {
    // The name of a deleted cluster can be used again. The new cluster is not what the old snapshot
    // describes, so a snapshot counts only when it is newer than the stored cluster.
    let prefix = pg_quote_literal(SNAPSHOT_PREFIX);
    let sql = format!(
        "SELECT s.value::text, c.id, coalesce(c.properties->>'location', '') FROM state_kv s \
         JOIN LATERAL (SELECT min(r.id) AS id FROM ontology_resource r \
           WHERE r.object_type = 'Resource' AND r.properties->>'type' = 'kubernetes-cluster' \
             AND lower(r.properties->>'name') = lower(substr(s.key, length({prefix}) + 1)) \
           HAVING count(*) = 1) named ON true \
         JOIN ontology_resource c ON c.id = named.id \
         WHERE starts_with(s.key, {prefix}) \
           AND to_timestamp((s.value->>'observed_at_epoch_s')::bigint) >= date_trunc('second', c.created_at) \
           AND to_timestamp((s.value->>'observed_at_epoch_s')::bigint) >= NOW() - INTERVAL '{MAX_AGE_HOURS} hours' \
         ORDER BY s.key"
    );
    let (mut stored, mut described) = (0, Vec::new());
    for row in client.simple_query(&sql).await?.rows {
        let [Some(raw), Some(cluster_id), Some(location)] = row.as_slice() else { continue };
        described.push(cluster_id.clone());
        let Ok(snapshot) = serde_json::from_str::<InventorySnapshotSubmission>(raw) else {
            eprintln!("[azure-inventory-observer] a stored cluster snapshot is not readable");
            continue;
        };
        let objects = project(cluster_id, location, &snapshot.resources);
        in_transaction(client, &store_sql(cluster_id, &objects, pins)).await?;
        stored += 1;
    }
    let described = pg_quote_literal(&Value::from(described).to_string());
    let left = format!(
        "SELECT id FROM ontology_resource o WHERE object_type = 'Resource' \
           AND starts_with(properties->>'type', '{TYPE_PREFIX}') \
           AND NOT ({described}::jsonb ? split_part(o.id, '/kubernetes/', 1))"
    );
    in_transaction(client, &delete_sql(&left)).await?;
    Ok(stored)
}

async fn in_transaction(client: &mut PgWireClient, statements: &str) -> Result<(), String> {
    let sql = format!(
        "BEGIN; SELECT set_config('fdai.ontology_writer_protocol', '2', true); {statements}; COMMIT"
    );
    if let Err(err) = client.simple_query(&sql).await {
        let _ = client.simple_query("ROLLBACK").await;
        return Err(err);
    }
    Ok(())
}

fn store_sql(cluster_id: &str, objects: &[Value], pins: &CatalogPins) -> String {
    let (version, digest) = pins.resource_sql();
    let (link_version, link_digest) = pins.link_sql("contains");
    let wanted = pg_quote_literal(&Value::from(objects.to_vec()).to_string());
    let children = pg_quote_literal(&format!("{cluster_id}/kubernetes/"));
    // The observer reports nothing for a cluster-wide kind that it may not list. Its Role allows
    // all of them or none, and a cluster always has a node.
    let sees_cluster_wide = objects.iter().any(|object| {
        let kind = object["envelope"]["type"].as_str().and_then(|name| name.strip_prefix(TYPE_PREFIX));
        kind.is_some_and(|kind| CLUSTER_WIDE.contains(&kind))
    });
    let kept = if sees_cluster_wide {
        String::new()
    } else {
        let types: Vec<String> =
            CLUSTER_WIDE.iter().map(|kind| pg_quote_literal(&format!("{TYPE_PREFIX}{kind}"))).collect();
        format!(" AND o.properties->>'type' NOT IN ({})", types.join(", "))
    };
    let gone = format!(
        "SELECT o.id FROM ontology_resource o WHERE o.object_type = 'Resource' \
           AND starts_with(o.id, {children}) \
           AND NOT EXISTS (SELECT 1 FROM kubernetes_wanted w WHERE w.id = o.id){kept}"
    );
    format!(
        "CREATE TEMP TABLE kubernetes_wanted ON COMMIT DROP AS \
           SELECT DISTINCT ON (id) id, parent, envelope \
           FROM jsonb_to_recordset({wanted}::jsonb) AS x(id text, parent text, envelope jsonb); \
         CREATE UNIQUE INDEX ON kubernetes_wanted (id); ANALYZE kubernetes_wanted; \
         INSERT INTO ontology_resource (id, object_type, properties, revision, type_version, catalog_digest) \
           SELECT id, 'Resource', envelope, 1, {version}, {digest} FROM kubernetes_wanted \
           ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW(), \
             revision = ontology_resource.revision + 1 \
           WHERE ontology_resource.properties IS DISTINCT FROM EXCLUDED.properties; \
         DELETE FROM ontology_link l USING kubernetes_wanted w \
           WHERE l.to_id = w.id AND l.link_type = 'contains' AND l.from_id <> w.parent; \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
           SELECT 'contains', parent, id, '{{}}'::jsonb, {link_version}, {link_digest} FROM kubernetes_wanted \
           ON CONFLICT (from_id, link_type, to_id) DO NOTHING; \
         {}",
        delete_sql(&gone)
    )
}

/// Deletes the resources that `ids` selects, with what refers to them.
fn delete_sql(ids: &str) -> String {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=both callers pass a query built from quoted literals
    format!(
        "CREATE TEMP TABLE kubernetes_gone ON COMMIT DROP AS {ids}; \
         DELETE FROM ontology_finding WHERE resource_ref IN (SELECT id FROM kubernetes_gone); \
         DELETE FROM ontology_link WHERE from_id IN (SELECT id FROM kubernetes_gone); \
         DELETE FROM ontology_link WHERE to_id IN (SELECT id FROM kubernetes_gone); \
         DELETE FROM ontology_resource WHERE id IN (SELECT id FROM kubernetes_gone)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_that_the_observer_lists_has_a_resource_type() {
        let vocabulary = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../rule-catalog/vocabulary/resource-types.yaml"),
        )
        .unwrap_or_default();
        for kind in crate::aks_observer_snapshot::listed_kinds() {
            let name = type_of(kind).unwrap_or_default();
            assert!(vocabulary.contains(&format!("- id: {TYPE_PREFIX}{name}\n")), "{kind} is {name:?}");
        }
        assert_eq!(type_of("Secret"), None);
    }
}
