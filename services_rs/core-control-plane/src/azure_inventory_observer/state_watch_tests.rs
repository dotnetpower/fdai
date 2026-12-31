// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tests for the lane that reads only the state of the resources.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database, TempDb};
use super::*;
use fdai_http_runtime::axum;
use std::sync::Mutex;

const VM: &str = "/subscriptions/sub-test/resourceGroups/rg-test/providers/Microsoft.Compute/virtualMachines/vm-a";
const SERVER: &str = "/subscriptions/sub-test/resourceGroups/rg-test/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg-a";
const ENDPOINT: &str = "/subscriptions/sub-test/resourceGroups/rg-test/providers/Microsoft.Network/privateEndpoints/pe-a";

/// What Resource Graph and the machine itself answer.
#[derive(Clone)]
struct Answers {
    graph_power: &'static str,
    real_power: &'static str,
    /// One answer for each question about the server; the last one stays.
    server: Vec<&'static str>,
    endpoint: &'static str,
    status: u16,
}

#[derive(Clone)]
struct Azure(Arc<Mutex<Answers>>);

impl Azure {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Answers {
            graph_power: "running",
            real_power: "running",
            server: vec!["Ready"],
            endpoint: "Succeeded",
            status: 200,
        })))
    }

    fn set(&self, change: impl FnOnce(&mut Answers)) {
        change(&mut self.0.lock().expect("answers"));
    }

    async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let answers = Arc::clone(&self.0);
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: String| {
            let mut now = answers.lock().expect("answers");
            let path = uri.path().to_ascii_lowercase();
            let reply = if path.contains("resourcegraph") {
                graph_reply(&mut now, &body)
            } else if path.ends_with("/instanceview") {
                json!({ "statuses": [{ "code": "ProvisioningState/succeeded" },
                    { "code": format!("PowerState/{}", now.real_power), "displayStatus": "VM", "level": "Info" }] })
            } else {
                json!({ "value": [] })
            };
            let status = axum::http::StatusCode::from_u16(now.status).expect("status");
            std::future::ready((status, reply.to_string()))
        });
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }
}

fn row(id: &str, kind: &str, properties: Value) -> Value {
    json!({ "id": id, "name": id.rsplit('/').next(), "type": kind, "location": "example-region",
            "subscriptionId": "sub-test", "resourceGroup": "rg-test", "properties": properties })
}

fn graph_reply(now: &mut Answers, body: &str) -> Value {
    let vm = json!({ "vmId": "1", "provisioningState": "Succeeded", "extended": { "instanceView": { "powerState": {
        "code": format!("PowerState/{}", now.graph_power), "displayStatus": "VM", "level": "Info" } } } });
    let vm = row(VM, "microsoft.compute/virtualmachines", vm);
    let endpoint = row(ENDPOINT, "microsoft.network/privateendpoints", json!({ "provisioningState": now.endpoint, "a": 1 }));
    let mut server = || {
        let state = if now.server.len() > 1 { now.server.remove(0) } else { now.server[0] };
        row(SERVER, "microsoft.dbforpostgresql/flexibleservers", json!({ "state": state, "version": "16" }))
    };
    let subscription = json!({ "id": "/subscriptions/sub-test", "name": "sub", "type": "microsoft.resources/subscriptions",
        "subscriptionId": "sub-test", "properties": {} });
    let group = row("/subscriptions/sub-test/resourceGroups/rg-test", "microsoft.resources/subscriptions/resourcegroups",
        json!({ "provisioningState": "Succeeded" }));
    let data = if body.contains("where id in~") {
        let mut found = Vec::new();
        if body.contains("privateendpoints") {
            found.push(endpoint);
        }
        if body.contains("flexibleservers") {
            found.push(server());
        }
        found
    } else if body.contains("union (ResourceContainers") {
        let mut found = vec![vm, server(), subscription];
        if now.endpoint != "Succeeded" {
            found.push(endpoint);
        }
        found
    } else if body.contains("\"ResourceContainers ") {
        vec![subscription, group]
    } else if body.contains("\"Resources | project") {
        vec![vm, server(), endpoint]
    } else {
        Vec::new()
    };
    json!({ "data": data, "resultTruncated": "false" })
}

async fn state(db: &TempDb, id: &str) -> String {
    let sql = format!("SELECT coalesce(properties->'properties'->>'state', '') FROM ontology_resource WHERE id = '{}'", to_neutral_id(id));
    query(&db.config, &sql).await[0][0].clone()
}

async fn journal_entries(db: &TempDb) -> usize {
    query(&db.config, "SELECT count(*) FROM inventory_observation_journal").await[0][0].parse().expect("number")
}

/// Forgets that this lane changed something lately, as if a minute had passed.
async fn let_a_minute_pass(db: &TempDb) {
    let sql = format!("UPDATE state_kv SET value = value - 'recent' WHERE key = '{STATE_READ_KV_KEY}'");
    query(&db.config, &sql).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_changed_state_is_stored_once_and_an_older_answer_does_not_undo_it() {
    with_temp_database(|db| async move {
        let azure = Azure::new();
        let observer = db.observer(&azure.serve().await).await;
        observer.run_sync_once().await?;
        assert_eq!(state(&db, VM).await, "PowerState/running");
        let mut seen = SeenStates::default();
        assert_eq!(observer.watch_states_once(&mut seen).await?, Some(StateReport { changed: vec![], pages: 1 }));
        let before = journal_entries(&db).await;

        // The machine itself says more than a replica that already shows the end.
        azure.set(|now| (now.graph_power, now.real_power) = ("deallocated", "deallocating"));
        let report = observer.watch_states_once(&mut seen).await?.expect("a read");
        assert_eq!(report.changed, vec![to_neutral_id(VM)]);
        assert_eq!(state(&db, VM).await, "PowerState/deallocating");
        assert_eq!(seen.pause(1), MOVING_INTERVAL);
        azure.set(|now| now.real_power = "deallocated");
        observer.watch_states_once(&mut seen).await?;
        assert_eq!(state(&db, VM).await, "PowerState/deallocated");
        assert_eq!(seen.pause(1), interval());
        assert_eq!(journal_entries(&db).await, before + 2);

        // Resource Graph answers the deep lane from a replica that is still behind.
        azure.set(|now| now.graph_power = "running");
        observer.run_sync_once().await?;
        assert_eq!(state(&db, VM).await, "PowerState/deallocated");
        assert!(observer.watch_states_once(&mut seen).await?.expect("a read").changed.is_empty());

        // The deep lane finds nothing left to write once Resource Graph caught up.
        azure.set(|now| now.graph_power = "deallocated");
        let_a_minute_pass(&db).await;
        observer.run_sync_once().await?;
        assert_eq!(observer.snapshot.read().await.updated_count, 0);
        assert_eq!(journal_entries(&db).await, before + 2);
        Ok(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_difference_that_a_second_read_does_not_show_is_ignored_and_a_recovery_is_seen() {
    with_temp_database(|db| async move {
        let azure = Azure::new();
        let observer = db.observer(&azure.serve().await).await;
        observer.run_sync_once().await?;
        let mut seen = SeenStates::default();
        observer.watch_states_once(&mut seen).await?;

        azure.set(|now| now.server = vec!["Stopped", "Ready"]);
        assert!(observer.watch_states_once(&mut seen).await?.expect("a read").changed.is_empty());
        azure.set(|now| (now.server, now.endpoint) = (vec!["Stopped"], "Failed"));
        assert_eq!(observer.watch_states_once(&mut seen).await?.expect("a read").changed.len(), 2);
        assert_eq!((state(&db, SERVER).await.as_str(), state(&db, ENDPOINT).await.as_str()), ("Stopped", "Failed"));
        let alerts = "SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
             AND value->>'category' = 'resource_state_degraded'";
        let alerts_now = query(&db.config, alerts).await[0][0].clone();
        assert_eq!(alerts_now, "1", "one alert about the stopped server");

        // A deployment that succeeded is no longer in the answer.
        azure.set(|now| now.endpoint = "Succeeded");
        observer.watch_states_once(&mut seen).await?;
        assert_eq!(state(&db, ENDPOINT).await, "Succeeded");
        observer.run_sync_once().await?;
        assert_eq!(query(&db.config, alerts).await[0][0], alerts_now);

        // A read that failed leaves the time of the last good one.
        let read = format!("SELECT value->>'scopes_read' FROM state_kv WHERE key = '{STATE_READ_KV_KEY}'");
        let good = query(&db.config, &read).await[0][0].clone();
        assert!(good.contains(&scope_prefix_for_subscription("sub-test")), "{good}");
        azure.set(|now| now.status = 403);
        assert!(observer.watch_states_once(&mut seen).await.is_err());
        assert_eq!(query(&db.config, &read).await[0][0], good);
        Ok(())
    })
    .await;
}

#[test]
fn a_patched_record_has_the_digest_of_a_full_read() {
    let vm = |power: &str| {
        let mut vm = row(VM, "microsoft.compute/virtualmachines", json!({ "vmId": "1", "hardwareProfile": { "vmSize": "x" },
            "provisioningState": "Succeeded", "extended": { "instanceView": { "powerState": { "code": power } } } }));
        vm["identity"] = json!({ "type": "SystemAssigned", "principalId": "p" });
        vm
    };
    let stored = project_arg_row(&vm("PowerState/running")).0.remove(0);
    let wanted = project_arg_row(&vm("PowerState/stopped")).0.remove(0);
    let patched = with_state(&stored.envelope_json, &vm("PowerState/stopped")["properties"]).expect("a record");
    assert_eq!(patched, wanted.envelope_json);
    assert_eq!(existing_row_fingerprint(&patched), wanted.compare_fingerprint);

    // A resource that only the listing named waits for the lane that reads everything.
    let mut listed = vm("PowerState/running");
    listed["properties"] = json!({});
    let listed = project_arg_row(&listed).0.remove(0);
    assert_eq!(with_state(&listed.envelope_json, &vm("PowerState/stopped")["properties"]), None);
}

#[test]
fn a_failed_deployment_counts_beside_the_run_state() {
    assert_eq!(state_of(&json!({ "state": "Ready", "provisioningState": "Failed" })), "Ready|failed");
    assert_eq!(state_of(&json!({ "provisioningState": "Succeeded" })), "Succeeded");
    assert!(is_moving("PowerState/starting") && is_moving("InProgress") && !is_moving("PowerState/stopped"));
    assert!(!is_moving("Failed|failed"));
}

#[test]
fn a_long_answer_is_asked_for_less_often() {
    let seen = SeenStates::default();
    assert_eq!(seen.pause(1), Duration::from_secs(DEFAULT_INTERVAL_SECS));
    assert_eq!(seen.pause(4), Duration::from_secs(DEFAULT_INTERVAL_SECS + 15));
    assert_eq!(seen.pause(500), LONGEST_PAUSE);
}
