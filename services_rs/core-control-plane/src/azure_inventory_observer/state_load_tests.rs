// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Measures the lanes against a made-up Azure with many subscriptions. Resource Graph refuses more than
//! 15 questions within 5 seconds, as the real one does.
#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::with_temp_database;
use super::*;
use fdai_http_runtime::axum;
use std::sync::Mutex;

const QUOTA: usize = 15;
const WINDOW: Duration = Duration::from_secs(5);

struct Cloud {
    subscriptions: Vec<String>,
    resources: Vec<Value>,
    /// Machines that are switched off.
    off: BTreeSet<String>,
    graph: Vec<Instant>,
    refused: usize,
    direct: usize,
    questions: BTreeMap<String, usize>,
}

fn subscription_id(n: usize) -> String {
    format!("00000000-0000-0000-0000-{n:012}")
}

impl Cloud {
    /// `running` of the `each` resources of a subscription report whether they run.
    fn new(subscriptions: usize, each: usize, running: usize) -> Self {
        let subscriptions: Vec<String> = (1..=subscriptions).map(subscription_id).collect();
        let mut resources = Vec::new();
        for sub in &subscriptions {
            for n in 0..each {
                let (kind, properties) = match n {
                    n if n < running => ("Microsoft.Compute/virtualMachines", json!({ "vmId": format!("{n}"), "provisioningState": "Succeeded",
                        "hardwareProfile": { "vmSize": "Standard_D2s_v5" } })),
                    n if n % 97 == 0 => ("Microsoft.Network/privateEndpoints", json!({ "provisioningState": "Failed" })),
                    n if n % 3 == 0 => ("Microsoft.Network/networkInterfaces", json!({ "provisioningState": "Succeeded", "macAddress": "00" })),
                    n if n % 3 == 1 => ("Microsoft.Compute/disks", json!({ "provisioningState": "Succeeded", "diskSizeGB": 128 })),
                    _ => ("Microsoft.Storage/storageAccounts", json!({ "provisioningState": "Succeeded", "minimumTlsVersion": "TLS1_2" })),
                };
                let group = format!("rg-{}", n % 10);
                let id = format!("/subscriptions/{sub}/resourceGroups/{group}/providers/{kind}/item-{n}");
                resources.push(json!({ "id": id, "name": format!("item-{n}"), "type": kind.to_ascii_lowercase(), "location": "example-region",
                    "subscriptionId": sub, "resourceGroup": group, "properties": properties }));
            }
        }
        Self { subscriptions, resources, off: BTreeSet::new(), graph: Vec::new(), refused: 0, direct: 0, questions: BTreeMap::new() }
    }

    fn power(&self, id: &str) -> Value {
        let code = if self.off.contains(&id.to_ascii_lowercase()) { "deallocated" } else { "running" };
        json!({ "code": format!("PowerState/{code}"), "displayStatus": "VM", "level": "Info" })
    }

    fn shown(&self, resource: &Value) -> Value {
        let mut row = resource.clone();
        if text(&row, "type") == VIRTUAL_MACHINE {
            row["properties"]["extended"] = json!({ "instanceView": { "powerState": self.power(text(&row, "id")) } });
        }
        row
    }

    fn containers(&self) -> Vec<Value> {
        let mut rows = Vec::new();
        for sub in &self.subscriptions {
            rows.push(json!({ "id": format!("/subscriptions/{sub}"), "name": sub, "type": "microsoft.resources/subscriptions",
                "subscriptionId": sub, "properties": {} }));
            for n in 0..10 {
                rows.push(json!({ "id": format!("/subscriptions/{sub}/resourceGroups/rg-{n}"), "name": format!("rg-{n}"),
                    "type": "microsoft.resources/subscriptions/resourcegroups", "location": "example-region",
                    "subscriptionId": sub, "resourceGroup": format!("rg-{n}"), "properties": { "provisioningState": "Succeeded" } }));
            }
        }
        rows
    }

    fn ask(&mut self, body: &Value) -> (u16, Value) {
        let now = Instant::now();
        if self.graph.iter().rev().take_while(|at| now.duration_since(**at) < WINDOW).count() >= QUOTA {
            self.refused += 1;
            return (429, json!({ "error": { "code": "RateLimiting" } }));
        }
        self.graph.push(now);
        let query = text(body, "query");
        *self.questions.entry(query.chars().take(48).collect()).or_default() += 1;
        let rows: Vec<Value> = if query.contains("where id in~") {
            let query = query.to_ascii_lowercase();
            self.resources.iter().filter(|r| query.contains(&format!("'{}'", text(r, "id").to_ascii_lowercase()))).map(|r| self.shown(r)).collect()
        } else if query.contains("union (ResourceContainers") {
            let listed = |r: &&Value| text(r, "type") == VIRTUAL_MACHINE || r["properties"]["provisioningState"] == "Failed";
            let own = self.containers().into_iter().filter(|r| text(r, "type") == "microsoft.resources/subscriptions");
            self.resources.iter().filter(listed).map(|r| self.shown(r)).chain(own).collect()
        } else if query.starts_with("ResourceContainers ") {
            self.containers()
        } else if query.starts_with("Resources | project") {
            self.resources.iter().map(|r| self.shown(r)).collect()
        } else {
            Vec::new()
        };
        let from = body["options"]["$skipToken"].as_str().and_then(|raw| raw.parse::<usize>().ok()).unwrap_or(0);
        let mut reply = json!({ "data": rows.iter().skip(from).take(ARG_PAGE_SIZE).collect::<Vec<_>>(), "totalRecords": rows.len(), "resultTruncated": "false" });
        if from + ARG_PAGE_SIZE < rows.len() {
            reply["$skipToken"] = json!((from + ARG_PAGE_SIZE).to_string());
        }
        (200, reply)
    }

    /// The most questions to Resource Graph within one window, and all of them.
    fn busiest(&self) -> usize {
        (0..self.graph.len()).map(|i| self.graph[i..].iter().take_while(|at| at.duration_since(self.graph[i]) < WINDOW).count()).max().unwrap_or(0)
    }

    fn forget_calls(&mut self) {
        self.graph.clear();
        self.questions.clear();
        (self.refused, self.direct) = (0, 0);
    }
}

async fn serve(cloud: &Arc<Mutex<Cloud>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let cloud = Arc::clone(cloud);
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: String| {
        let cloud = Arc::clone(&cloud);
        async move {
            let path = String::from(uri.path());
            let lower = path.to_ascii_lowercase();
            let graph = lower.contains("resourcegraph");
            // As long as the real answers took from this computer.
            tokio::time::sleep(Duration::from_millis(if graph { 1000 } else { 200 })).await;
            let mut cloud = cloud.lock().expect("cloud");
            let (status, reply) = if graph {
                cloud.ask(&fdai_http_runtime::serde_json::from_str(&body).unwrap_or_default())
            } else {
                cloud.direct += 1;
                let sub = lower.split('/').nth(2).unwrap_or("").to_owned();
                (200, if let Some(id) = lower.strip_suffix("/instanceview") {
                    json!({ "statuses": [cloud.power(id)] })
                } else if lower.ends_with("/resources") {
                    json!({ "value": cloud.resources.iter().filter(|r| text(r, "subscriptionId") == sub).collect::<Vec<_>>() })
                } else if lower.ends_with("/resourcegroups") {
                    json!({ "value": cloud.containers().into_iter().filter(|r| text(r, "subscriptionId") == sub && r["resourceGroup"].is_string()).collect::<Vec<_>>() })
                } else {
                    json!({ "value": [] })
                })
            };
            (axum::http::StatusCode::from_u16(status).expect("status"), reply.to_string())
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures for minutes: set FDAI_STATE_LOAD to subscriptions,resources each,running each"]
async fn how_long_a_change_takes_with_many_subscriptions() {
    let Ok(wanted) = std::env::var("FDAI_STATE_LOAD") else { return };
    let size: Vec<usize> = wanted.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    let [subscriptions, each, running] = size[..] else { panic!("FDAI_STATE_LOAD needs three numbers") };
    with_temp_database(move |db| async move {
        let cloud = Arc::new(Mutex::new(Cloud::new(subscriptions, each, running)));
        let ids = cloud.lock().expect("cloud").subscriptions.clone();
        let mut observer = db.observer(&serve(&cloud).await).await;
        observer.config = Arc::new(ObserverConfig { subscription_ids: ids, ..(*observer.config).clone() });
        let tell = |what: &str, started: Instant| {
            let mut now = cloud.lock().expect("cloud");
            println!("LOAD {wanted} | {what} | {:.1} s | graph {} | busiest 5 s {} | refused {} | direct {}",
                started.elapsed().as_secs_f32(), now.graph.len(), now.busiest(), now.refused, now.direct);
            now.forget_calls();
        };
        for what in ["deep first", "deep again"] {
            let at = Instant::now();
            observer.run_sync_once().await?;
            println!("LOAD questions {:?}", cloud.lock().expect("cloud").questions);
            tell(what, at);
        }
        let at = Instant::now();
        observer.run_fast_sync_once().await?;
        tell("fast again", at);
        let mut seen = SeenStates::default();
        for (what, off) in [("states first", 0), ("states unchanged", 0), ("one machine off", 1), ("40 machines off", 40), ("states after that", 0)] {
            {
                let mut now = cloud.lock().expect("cloud");
                let more: Vec<String> = now.resources.iter().filter(|r| text(r, "type") == VIRTUAL_MACHINE)
                    .map(|r| text(r, "id").to_ascii_lowercase()).filter(|id| !now.off.contains(id)).take(off).collect();
                now.off.extend(more);
            }
            let at = Instant::now();
            let report = observer.watch_states_once(&mut seen).await?.expect("a read");
            assert_eq!(report.changed.len(), off, "{what}");
            println!("LOAD pages {} next start after {:?}", report.pages, seen.pause(report.pages));
            tell(what, at);
        }
        // All lanes at once, as in an installation: how long until a change is stored, and is anything refused?
        observer.spawn_state_watch();
        for (deep, every) in [(true, 60), (false, 30)] {
            let observer = observer.clone();
            tokio::spawn(async move {
                loop {
                    let at = Instant::now();
                    let done = if deep { observer.run_sync_once().await } else { observer.run_fast_sync_once().await };
                    println!("LOAD lane deep={deep} {:.1} s skipped {:?}", at.elapsed().as_secs_f32(), done.map(|d| d.is_skipped()));
                    tokio::time::sleep(Duration::from_secs(every).saturating_sub(at.elapsed()).max(Duration::from_secs(1))).await;
                }
            });
        }
        let at = Instant::now();
        let mut delays = Vec::new();
        let cfg = PgConnectionConfig::from_dsn(&db.dsn)?;
        for turn in 0..8_u64 {
            tokio::time::sleep(Duration::from_secs(7 + turn % 5 * 3)).await;
            let id = {
                let mut now = cloud.lock().expect("cloud");
                let id = now.resources.iter().rev().filter(|r| text(r, "type") == VIRTUAL_MACHINE)
                    .map(|r| text(r, "id").to_ascii_lowercase()).find(|id| !now.off.contains(id)).expect("a machine");
                now.off.insert(id.clone());
                id
            };
            let changed = Instant::now();
            println!("LOAD switched off at {}", current_unix_ms());
            let mut client = PgWireClient::connect(&cfg).await?;
            loop {
                let rows = stored_rows(&mut client, &[to_neutral_id(&id)], false).await?;
                if rows.values().any(|row| stored_state(row).ends_with("deallocated")) { break }
                assert!(changed.elapsed() < Duration::from_secs(180), "the change did not arrive");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let _ = client.terminate().await;
            println!("LOAD stored at {}", current_unix_ms());
            delays.push(format!("{:.1}", changed.elapsed().as_secs_f32()));
        }
        println!("LOAD {wanted} delays {delays:?}");
        tell("all lanes together", at);
        Ok(())
    })
    .await;
}
