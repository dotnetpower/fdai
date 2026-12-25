//! PostgreSQL tests for enrollments and stream positions, through the HTTP routes.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::aks_observer_snapshot::build_submission;
use crate::test_database::{with_test_database, TestDatabase};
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
        let path = "/v1/connector/snapshots";
        let submission = build_submission(CLUSTER, Vec::new(), generation).expect("submission");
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
