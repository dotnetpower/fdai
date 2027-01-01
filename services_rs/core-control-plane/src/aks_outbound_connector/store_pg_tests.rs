// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests for enrollments and stream positions, through the HTTP routes.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::aks_observer_snapshot::build_submission;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_contracts::aks_outbound_connector::InventorySnapshotResource;
use fdai_http_runtime::axum::{self, body::Body};
use fdai_http_runtime::serde_json;
use fdai_http_runtime::http_body_util::BodyExt as _;
use fdai_http_runtime::hyper_util::client::legacy::{connect::HttpConnector, Client};
use fdai_http_runtime::hyper_util::rt::TokioExecutor;

const MASTER: &[u8] = b"test-master-key-0123456789abcdef";
const OPERATOR: &str = "test-operator-token-0123456789";
const PRINCIPAL: &str = "entra:tenant-001:client-002";
const CLUSTER: &str = "aks-private-01";

fn gateway(key: Option<&[u8]>) -> ConnectorGatewayState {
    let mut state = ConnectorGatewayState::with_secrets(MASTER.to_vec(), String::from(OPERATOR))
        .expect("gateway");
    state.edge_attestation_key = Arc::new(key.map(<[u8]>::to_vec));
    state
}

/// One replica of Core. Each has its own memory and shares only the database.
struct Replica {
    origin: String,
    client: Client<HttpConnector, Body>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Replica {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Replica {
    async fn start(db: &TestDatabase) -> Self {
        let mut state = gateway(Some(MASTER));
        state.database = Some(Arc::new(db.cfg.clone()));
        Self::serve(state).await
    }

    async fn serve(state: ConnectorGatewayState) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("address"));
        let app = build_connector_gateway_routes(state);
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { origin, client: Client::builder(TokioExecutor::new()).build_http(), server }
    }

    async fn send(&self, request: axum::http::request::Builder, body: Vec<u8>) -> (u16, Value) {
        let request = request.header("content-type", "application/json").body(Body::from(body));
        let response = self.client.request(request.expect("request")).await.expect("response");
        let status = response.status().as_u16();
        let bytes = response.into_body().collect().await.expect("body").to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn operator(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.origin))
            .header(HEADER_OPERATOR_TOKEN, OPERATOR);
        self.send(request, body.to_string().into_bytes()).await
    }

    async fn enroll(&self, cluster_ref: &str, principal_ref: &str, replace: bool) -> (u16, Value) {
        let body = json!({
            "principal_ref": principal_ref, "cluster_ref": cluster_ref, "replace": replace,
            "actor": "operator-1",
        });
        self.operator("POST", "/v1/connector/enrollments", body).await
    }

    async fn snapshot(&self, key: &str, generation: i64) -> (u16, Value) {
        self.snapshot_of(key, generation, Vec::new()).await
    }

    async fn snapshot_of(
        &self,
        key: &str,
        generation: i64,
        resources: Vec<InventorySnapshotResource>,
    ) -> (u16, Value) {
        let path = "/v1/connector/snapshots";
        let submission = build_submission(CLUSTER, resources, generation).expect("submission");
        let body = serde_json::to_vec(&submission).expect("body");
        let now = current_unix_epoch_s();
        let tag = compute_edge_attestation_hex(key.as_bytes(), now, "POST", path, PRINCIPAL, &body);
        let version = observer_key_version(key).expect("key version");
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(format!("{}{path}", self.origin))
            .header(HEADER_WORKLOAD_PRINCIPAL, PRINCIPAL)
            .header(HEADER_EDGE_TIMESTAMP, now.to_string())
            .header(HEADER_EDGE_KEY_VERSION, version.to_string())
            .header(HEADER_EDGE_ATTESTATION, tag);
        self.send(request, body).await
    }
}

fn key_of(reply: &Value) -> String {
    String::from(reply["observer_key"].as_str().expect("observer key"))
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_enrollment_survives_a_restart_and_a_revocation_reaches_every_replica() {
    with_test_database(|db| async move {
        let first = Replica::start(&db).await;
        let now = current_unix_epoch_s();
        let unknown = issue_observer_key(MASTER, PRINCIPAL, 1);
        assert_eq!(first.snapshot(&unknown, now).await.0, 403, "not enrolled yet");

        let (status, enrolled) = first.enroll(CLUSTER, PRINCIPAL, false).await;
        assert_eq!((status, &enrolled["status"]), (201, &json!("active")), "{enrolled}");
        let key = key_of(&enrolled);
        assert_eq!(first.snapshot(&key, now).await.0, 201);
        drop(first);

        // A new process knows the enrollment and the last snapshot.
        let second = Replica::start(&db).await;
        let third = Replica::start(&db).await;
        assert_eq!(second.snapshot(&key, now - 1).await.0, 409, "older than the stored snapshot");
        assert_eq!(second.snapshot(&key, now + 1).await.0, 201);
        assert_eq!(third.snapshot(&key, now).await.0, 409, "the other replica took a newer one");

        // Replacing the key stops the old one on every replica.
        assert_eq!(second.enroll(CLUSTER, PRINCIPAL, false).await.0, 409);
        let (status, replaced) = second.enroll(CLUSTER, PRINCIPAL, true).await;
        assert_eq!((status, &replaced["enrollment"]["key_version"]), (201, &json!(2)));
        let new_key = key_of(&replaced);
        assert_ne!(key, new_key);
        assert_eq!(third.snapshot(&key, now + 2).await.0, 403);
        assert_eq!(third.snapshot(&new_key, now + 2).await.0, 201);

        let revoke = json!({ "principal_ref": PRINCIPAL, "reason": "retired", "actor": "operator-2" });
        for _ in 0..2 {
            let (status, revoked) =
                second.operator("POST", "/v1/connector/enrollments/revoke", revoke.clone()).await;
            assert_eq!((status, &revoked["status"]), (200, &json!("revoked")));
        }
        assert_eq!(third.snapshot(&new_key, now + 3).await.0, 403);

        // Enrolling again issues a third key; the revoked one stays dead.
        let (_, again) = third.enroll(CLUSTER, PRINCIPAL, false).await;
        assert_eq!(second.snapshot(&new_key, now + 3).await.0, 403);
        assert_eq!(second.snapshot(&key_of(&again), now + 3).await.0, 201);

        let (_, listed) = third.operator("GET", "/v1/connector/enrollments", Value::Null).await;
        assert_eq!(listed["enrollments"][0]["stream"]["snapshot_generation"], json!(now + 3));

        let stored = db.query("SELECT value::text FROM state_kv").await;
        let audit = db.query("SELECT action_kind, actor, entry::text FROM audit_log ORDER BY seq").await;
        let steps: Vec<(&str, &str)> =
            audit.iter().map(|row| (row[0].as_str(), row[1].as_str())).collect();
        let enrolled = ("aks_connector.enrollment.enrolled", "operator-1");
        let revoked = ("aks_connector.enrollment.revoked", "operator-2");
        assert_eq!(steps, [enrolled, enrolled, revoked, enrolled], "one entry per change");
        let written = format!("{stored:?}{audit:?}{listed}");
        assert!(!written.contains("fdaiobs1."), "a key is never stored, audited, or listed");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_newest_snapshot_of_a_cluster_becomes_its_resources() {
    use crate::azure_inventory_observer::store_cluster_snapshots;
    with_test_database(|db| async move {
        crate::catalog_sync::synchronize(&crate::catalog_materializer::resolve_repo_root(), &db.cfg, false).await.expect("catalog");
        let object = |kind: &str, namespace: &str, name: &str, version: &str| InventorySnapshotResource {
            resource_uid: format!("uid-{name}"),
            api_version: String::from("v1"),
            kind: String::from(kind),
            namespace: String::from(namespace),
            name: String::from(name),
            resource_version: String::from(version),
            images: if kind == "CronJob" { vec![String::from("reg.example/web:1")] } else { Vec::new() },
            init_images: if kind == "CronJob" { vec![String::from("reg.example/setup:1")] } else { Vec::new() },
        };
        let cluster = |id: &str| {
            format!(
                "INSERT INTO ontology_resource (id, object_type, properties, created_at) VALUES ('{id}', 'Resource', \
                 '{{\"type\":\"kubernetes-cluster\",\"name\":\"AKS-Private-01\",\"location\":\"r\"}}', \
                 NOW() - INTERVAL '1 hour')"
            )
        };
        let tree = "SELECT regexp_replace(l.from_id, '.*/', ''), regexp_replace(l.to_id, '.*/', '') FROM ontology_link l \
             JOIN ontology_resource r ON r.id = l.to_id WHERE l.link_type = 'contains' ORDER BY 2";
        let changed = "SELECT coalesce(sum(revision), 0)::text FROM ontology_resource WHERE object_type = 'Resource' AND id LIKE '%/kubernetes/%'";
        let replica = Replica::start(&db).await;
        let key = key_of(&replica.enroll(CLUSTER, PRINCIPAL, false).await.1);
        let now = current_unix_epoch_s();
        let first = |version: &str| {
            vec![
                object("Namespace", "", "shop", version),
                object("Node", "", "node1", version),
                object("Pod", "shop", "web", version),
                object("CronJob", "hidden", "job", version),
                object("Widget", "shop", "unknown", version),
            ]
        };

        // Nothing is stored for a cluster that the inventory does not know, or knows twice.
        assert_eq!(replica.snapshot_of(&key, now, first("1")).await.0, 201);
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert!(db.query(tree).await.is_empty());
        db.query(&cluster("s/aks")).await;
        db.query(&cluster("t/aks")).await;
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert!(db.query(tree).await.is_empty());
        db.query("DELETE FROM ontology_resource WHERE id = 't/aks'").await;

        store_cluster_snapshots(&db.cfg).await.expect("stored");
        let expected = [["aks", "uid-job"], ["aks", "uid-node1"], ["aks", "uid-shop"], ["uid-shop", "uid-web"]];
        assert_eq!(db.query(tree).await, expected);
        let pod = "SELECT properties->>'type', properties->'properties'->>'namespace', properties->>'location' \
             FROM ontology_resource WHERE id = 's/aks/kubernetes/pod/uid-web'";
        assert_eq!(db.query(pod).await, [["kubernetes.pod", "shop", "r"]]);
        let images = "SELECT properties->'properties'->>'images', properties->'properties'->>'initImages' FROM ontology_resource \
             WHERE properties->'properties' ? 'images'";
        assert_eq!(db.query(images).await, [["[\"reg.example/web:1\"]", "[\"reg.example/setup:1\"]"]]);

        // A status report of a pod moves its version and changes nothing here.
        assert_eq!(db.query(changed).await, [["4"]]);
        assert_eq!(replica.snapshot_of(&key, now + 1, first("2")).await.0, 201);
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert_eq!(db.query(changed).await, [["4"]]);

        // An observer that may no longer list nodes and namespaces shows none of them.
        let pod = vec![object("Pod", "shop", "web2", "1")];
        assert_eq!(replica.snapshot_of(&key, now + 2, pod).await.0, 201);
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert_eq!(db.query(tree).await, [["aks", "uid-node1"], ["aks", "uid-shop"], ["aks", "uid-web2"]]);
        let node = vec![object("Node", "", "node2", "1")];
        assert_eq!(replica.snapshot_of(&key, now + 3, node).await.0, 201);
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert_eq!(db.query(tree).await, [["aks", "uid-node2"]]);

        // An observer that stopped a day ago says nothing about today. Its next report does.
        let age = |hours: u32| {
            format!(
                "UPDATE state_kv SET value = jsonb_set(value, '{{observed_at_epoch_s}}', \
                   to_jsonb({now} + 3 - {hours} * 3600)) WHERE key LIKE 'aks-connector:snapshot:v1:%'"
            )
        };
        db.query("UPDATE ontology_resource SET created_at = NOW() - INTERVAL '9 days' WHERE id = 's/aks'").await;
        for (hours, left) in [(23, "1"), (25, "0"), (0, "1")] {
            db.query(&age(hours)).await;
            store_cluster_snapshots(&db.cfg).await.expect("stored");
            let objects = "SELECT count(*)::text FROM ontology_resource WHERE id LIKE 's/aks/kubernetes/%'";
            assert_eq!(db.query(objects).await, [[left]], "{hours} hours");
        }

        // The objects go with their cluster, and a new cluster of that name does not get them back.
        db.query("DELETE FROM ontology_link").await;
        db.query("DELETE FROM ontology_resource WHERE id = 's/aks'").await;
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert_eq!(db.query("SELECT count(*)::text FROM ontology_resource WHERE id LIKE 's/%'").await, [["0"]]);
        db.query(&cluster("s/aks").replace("NOW() - INTERVAL '1 hour'", "NOW() + INTERVAL '1 hour'")).await;
        store_cluster_snapshots(&db.cfg).await.expect("stored");
        assert_eq!(db.query(tree).await, Vec::<Vec<String>>::new());
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn parallel_requests_leave_one_observer_and_one_newest_snapshot() {
    with_test_database(|db| async move {
        let replicas = [Replica::start(&db).await, Replica::start(&db).await];
        let other = "entra:tenant-001:client-003";
        let (a, b) = tokio::join!(
            replicas[0].enroll(CLUSTER, PRINCIPAL, false),
            replicas[1].enroll(CLUSTER, other, false),
        );
        let mut statuses = [a.0, b.0];
        statuses.sort_unstable();
        assert_eq!(statuses, [201, 409], "one cluster has one active observer");

        if a.0 != 201 {
            let revoke = json!({ "principal_ref": other, "reason": "test", "actor": "operator-1" });
            replicas[0].operator("POST", "/v1/connector/enrollments/revoke", revoke).await;
            assert_eq!(replicas[0].enroll(CLUSTER, PRINCIPAL, false).await.0, 201);
        }
        let key = issue_observer_key(MASTER, PRINCIPAL, 1);
        let now = current_unix_epoch_s();
        let sent = (0..12_i64).map(|n| {
            let (replica, key) = (&replicas[(n % 2) as usize], key.as_str());
            async move { replica.snapshot(key, now + n).await.0 }
        });
        let answers = futures_join(sent.collect()).await;
        assert!(answers.iter().all(|status| [201, 409].contains(status)), "{answers:?}");
        assert_eq!(answers[11], 201, "the newest snapshot is never refused");
        let (_, listed) = replicas[0].operator("GET", "/v1/connector/enrollments", Value::Null).await;
        let kept = listed["enrollments"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["status"] == "active"))
            .map(|item| item["stream"]["snapshot_generation"].clone());
        assert_eq!(kept, Some(json!(now + 11)));
    })
    .await;
}

/// Runs all futures at once and returns their results in order.
async fn futures_join<F: std::future::Future<Output = u16>>(futures: Vec<F>) -> Vec<u16> {
    let mut futures: Vec<_> = futures.into_iter().map(|f| (Box::pin(f), None)).collect();
    std::future::poll_fn(move |context| {
        for (future, result) in &mut futures {
            if result.is_none() {
                if let std::task::Poll::Ready(value) = future.as_mut().poll(context) {
                    *result = Some(value);
                }
            }
        }
        if futures.iter().all(|(_, result)| result.is_some()) {
            std::task::Poll::Ready(futures.iter().filter_map(|(_, result)| *result).collect())
        } else {
            std::task::Poll::Pending
        }
    })
    .await
}

#[tokio::test]
async fn enrollment_is_closed_without_an_operator_token_a_key_or_a_database() {
    let body = json!({ "principal_ref": PRINCIPAL, "cluster_ref": CLUSTER, "actor": "operator-1" });
    let replica = Replica::serve(gateway(Some(MASTER))).await;
    assert_eq!(replica.operator("POST", "/v1/connector/enrollments", body.clone()).await.0, 503);
    let anonymous = axum::http::Request::builder()
        .method("POST")
        .uri(format!("{}/v1/connector/enrollments", replica.origin));
    let status = replica.send(anonymous, body.to_string().into_bytes()).await.0;
    assert!([401, 403].contains(&status), "{status}");

    let replica = Replica::serve(gateway(None)).await;
    assert_eq!(replica.operator("POST", "/v1/connector/enrollments", body).await.0, 503);
    let key = issue_observer_key(MASTER, PRINCIPAL, 1);
    assert_eq!(replica.snapshot(&key, 1_000).await.0, 503, "closed while no key is configured");
}
