// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the 15 agents in this process and passes events between them.
//!
//! Agents do not call each other. Each one receives the topics that its contract lists, and
//! publishes the topics that it owns, through the event log in [`store`]. No message broker is
//! involved. All replicas share the work, because a delivery is locked in the database.

pub(crate) mod agents;
mod controls;
mod tasks;
pub(crate) mod store;

#[cfg(test)]
mod tests;

use fdai_agents::{AgentName, NewEvent, SPECS};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    response::Response,
    routing::get,
    Router,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper;
use fdai_http_runtime::serde_json::{self, json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use store::{cell, AgentTx, Claimed};
use tokio::sync::{broadcast, Notify};

use crate::azure_inventory_observer::InventoryStreamEvent;

pub(crate) use agents::forseti::remember_findings;
pub use agents::huginn::IncomingSignal;
use crate::pantheon_control_loop::canonical_incident_projection::already_done_sql as incident_event_already_done_sql;

/// Where collectors and webhooks send signals. The signal is stored before `send` returns.
#[derive(Clone)]
pub enum SignalSink {
    Runtime(AgentRuntime),
    #[cfg(test)]
    Channel(tokio::sync::mpsc::Sender<IncomingSignal>),
}

impl SignalSink {
    /// # Errors
    /// Returns an error when a signal could not be stored. The caller must not confirm it then.
    pub async fn send(&self, signals: &[IncomingSignal]) -> Result<(), String> {
        match self {
            Self::Runtime(runtime) => {
                let now = i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0);
                let events: Vec<NewEvent> = signals
                    .iter()
                    .flat_map(|signal| agents::huginn::normalize(signal, now))
                    .collect();
                runtime.publish(AgentName::Huginn, &events).await
            }
            #[cfg(test)]
            Self::Channel(sender) => {
                for signal in signals {
                    sender.send(signal.clone()).await.map_err(|error| error.to_string())?;
                }
                Ok(())
            }
        }
    }
}

/// A problem that the log and metric collector measured on one resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedAnomaly {
    pub resource_id: String,
    pub resource_type: String,
    /// [`LOG_ERROR_BURST`] or [`METRIC_STRESS`].
    pub symptom: &'static str,
    /// What was measured, for the person who reads it.
    pub detail: String,
}

/// Many of the log records of a resource are errors.
pub const LOG_ERROR_BURST: &str = "log_error_burst";
/// A platform metric is at a critical level. Unlike `metric_stress_critical` of an application, it
/// can also be an error count or an availability, so it does not ask for more capacity.
pub const METRIC_STRESS: &str = "metric_stress";

/// Passes what the collectors found to Huginn. A signal waits until the database has stored it.
pub fn relay_collectors(
    sink: SignalSink,
    mut inventory: broadcast::Receiver<InventoryStreamEvent>,
    mut anomalies: broadcast::Receiver<Vec<ObservedAnomaly>>,
) {
    use broadcast::error::RecvError;
    let signal = |resource: &str, kind: &str, change: &str, collector: &str| IncomingSignal {
        resource_id: resource.to_string(),
        resource_type: kind.to_string(),
        change_kind: change.to_string(),
        source: format!("fdai.delivery.{collector}"),
        ..IncomingSignal::default()
    };
    let inventory_sink = sink.clone();
    tokio::spawn(async move {
        loop {
            let signals: Vec<IncomingSignal> = match inventory.recv().await {
                Ok(change) if change.delta_total == 0 => continue,
                Ok(change) => {
                    let kind = format!("inventory.{}", change.lane);
                    let ids = &change.changed_resource_ids;
                    // The collector names a limited number of resources, so check all of them then.
                    if ids.is_empty() || change.delta_total > ids.len() || ids.len() > 256 {
                        vec![signal("*", &kind, "many_changes", "azure_inventory_observer")]
                    } else {
                        ids.iter()
                            .map(|id| signal(id, &kind, "delta", "azure_inventory_observer"))
                            .collect()
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    vec![signal("*", "inventory.resync", "missed_changes", "azure_inventory_observer")]
                }
                Err(RecvError::Closed) => return,
            };
            store_until_done(&inventory_sink, &signals).await;
        }
    });
    tokio::spawn(async move {
        loop {
            let signals: Vec<IncomingSignal> = match anomalies.recv().await {
                Ok(found) => found
                    .into_iter()
                    .map(|anomaly| IncomingSignal {
                        detail: Some(anomaly.detail),
                        ..signal(&anomaly.resource_id, &anomaly.resource_type, anomaly.symptom, "azure_log_observer")
                    })
                    .collect(),
                Err(RecvError::Lagged(_)) => {
                    vec![signal("*", "observability.resync", "missed_changes", "azure_log_observer")]
                }
                Err(RecvError::Closed) => return,
            };
            store_until_done(&sink, &signals).await;
        }
    });
}

async fn store_until_done(sink: &SignalSink, signals: &[IncomingSignal]) {
    while let Err(error) = sink.send(signals).await {
        eprintln!("[agents] collector signals wait for the database: {error}");
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// A resource that changed since Forseti last checked it.
pub(crate) struct ChangeMark {
    pub(crate) resource_id: String,
    marked_at: String,
}

const WORKERS: usize = 4;
/// Agents that do their scheduled work at the same time, so one long job does not hold up the others.
const TICK_WORKERS: usize = 4;
const IDLE_POLL: Duration = Duration::from_secs(2);
/// An agent that has not run for this long counts as stopped.
pub(crate) const STALE_AFTER_S: i64 = 120;
/// How often an agent that is still busy with its scheduled work says so.
const BEAT: Duration = Duration::from_secs(30);
/// Work that takes longer than this many beats hangs, and its agent counts as stopped again.
const MAX_BEATS: u32 = 20;

#[derive(Clone)]
pub struct AgentRuntime {
    pub(crate) cfg: PgConnectionConfig,
    pub(crate) wake: Arc<Notify>,
    /// Moves the agents' clock in tests. The database clock stays the source.
    pub(crate) clock_offset_s: i64,
    pub(crate) ports: Arc<Ports>,
}

type ExecutorAnswer<'a> = Pin<Box<dyn Future<Output = Result<(u16, Value), String>> + Send + 'a>>;

/// The isolated executor, which is the only component that can change a customer resource.
pub(crate) trait Executor: Send + Sync {
    fn call<'a>(&'a self, path: &'a str, body: &'a Value) -> ExecutorAnswer<'a>;
}

struct HttpExecutor;

impl Executor for HttpExecutor {
    fn call<'a>(&'a self, path: &'a str, body: &'a Value) -> ExecutorAnswer<'a> {
        Box::pin(crate::alert_hil_thor_bridge::post_thor_json(path, body))
    }
}

type PriceAnswer<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// The public price list of Azure.
pub(crate) trait Prices: Send + Sync {
    fn ask<'a>(&'a self, filter: &'a str) -> PriceAnswer<'a>;
}

struct RetailPrices;

pub(crate) fn list_prices(filter: &str) -> PriceAnswer<'_> {
    RetailPrices.ask(filter)
}

impl Prices for RetailPrices {
    fn ask<'a>(&'a self, filter: &'a str) -> PriceAnswer<'a> {
        Box::pin(async move {
            let encoded: String = filter
                .bytes()
                .map(|byte| match byte {
                    b if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) => char::from(b).to_string(),
                    b => format!("%{b:02X}"),
                })
                .collect();
            let request = hyper::Request::get(format!("{PRICE_LIST}?$filter={encoded}"))
                .body(Full::new(hyper::body::Bytes::new()))
                .map_err(|error| error.to_string())?;
            let client = fdai_http_runtime::build_service_http_client::<Full<hyper::body::Bytes>>(
                PRICE_TIMEOUT,
                1,
                PRICE_TIMEOUT,
            );
            let exchange = async {
                let answer = client.request(request).await.map_err(|_| "prices_not_reachable")?;
                if !answer.status().is_success() {
                    return Err("prices_refused");
                }
                let body = Limited::new(answer.into_body(), 1024 * 1024).collect().await;
                serde_json::from_slice(&body.map_err(|_| "prices_incomplete")?.to_bytes())
                    .map_err(|_| "prices_invalid")
            };
            let answer = tokio::time::timeout(PRICE_TIMEOUT, exchange).await;
            answer.unwrap_or(Err("prices_timeout")).map_err(String::from)
        })
    }
}

type AppAnswer<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// The inside of AKS clusters, read with the reader identity of Core. The executor changes an app with
/// its own identity, so this look is an independent one.
pub(crate) trait Clusters: Send + Sync {
    /// The app at `path` in the interface of the cluster with this Azure path.
    fn app<'a>(&'a self, cluster: &'a str, path: &'a str) -> AppAnswer<'a>;
}

struct AzureClusters;

impl Clusters for AzureClusters {
    fn app<'a>(&'a self, cluster: &'a str, path: &'a str) -> AppAnswer<'a> {
        Box::pin(crate::azure_inventory_observer::cluster_object(cluster, path))
    }
}

const PRICE_LIST: &str = "https://prices.azure.com/api/retail/prices";
const PRICE_TIMEOUT: Duration = Duration::from_secs(4);

/// What the agents use outside the database.
pub(crate) struct Ports {
    pub(crate) executor: Box<dyn Executor>,
    pub(crate) prices: Box<dyn Prices>,
    pub(crate) clusters: Box<dyn Clusters>,
    /// The workspaces that this installation reads, the most important one first.
    pub(crate) log_workspaces: fn() -> Vec<String>,
}

impl AgentRuntime {
    /// # Errors
    /// Returns an error when the connection string is not valid.
    pub fn new(dsn: &str) -> Result<Self, String> {
        Ok(Self {
            cfg: PgConnectionConfig::from_dsn(dsn)?,
            wake: Arc::new(Notify::new()),
            clock_offset_s: 0,
            ports: Arc::new(Ports { executor: Box::new(HttpExecutor), prices: Box::new(RetailPrices), clusters: Box::new(AzureClusters),
                log_workspaces: agents::log_destination::configured }),
        })
    }

    #[must_use]
    pub fn from_env() -> Option<Self> {
        let dsn = ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|dsn| !dsn.trim().is_empty()))?;
        Self::new(dsn.trim())
            .map_err(|error| eprintln!("[agents] not started: {error}"))
            .ok()
    }

    /// Starts all agents. They keep running until the process stops.
    pub fn spawn(&self) {
        for _ in 0..WORKERS {
            let runtime = self.clone();
            crate::keep_running::keep_running("agents", move || {
                let runtime = runtime.clone();
                async move {
                loop {
                    match runtime.run_next().await {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = tokio::time::timeout(IDLE_POLL, runtime.wake.notified()).await;
                        }
                        Err(error) => {
                            eprintln!("[agents] event log unavailable: {error}");
                            tokio::time::sleep(IDLE_POLL).await;
                        }
                    }
                }
            }
            });
        }
        for _ in 0..TICK_WORKERS {
            let runtime = self.clone();
            crate::keep_running::keep_running("agents", move || {
                let runtime = runtime.clone();
                async move {
                loop {
                    match runtime.tick_next().await {
                        Ok(true) => runtime.wake.notify_waiters(),
                        Ok(false) => tokio::time::sleep(IDLE_POLL).await,
                        Err(error) => {
                            eprintln!("[agents] scheduled work unavailable: {error}");
                            tokio::time::sleep(IDLE_POLL * 2).await;
                        }
                    }
                }
            }
            });
        }
    }

    /// Waits for the scheduled work of an agent. Work that takes long keeps the agent seen and its turn
    /// taken, until it counts as hanging.
    async fn while_seen<T>(&self, agent: AgentName, beat: Duration, work: impl Future<Output = T>) -> T {
        let mut work = std::pin::pin!(work);
        for _ in 0..MAX_BEATS {
            if let Ok(done) = tokio::time::timeout(beat, &mut work).await {
                return done;
            }
            let seen = format!(
                "UPDATE agent_runtime SET last_seen_at = clock_timestamp(), \
                 next_tick_at = clock_timestamp() + interval '60 seconds' WHERE agent = '{agent}'"
            );
            // The work may already hold the row for its last statement, so do not wait for the row here.
            let update = PgWireClient::query_once(&self.cfg, &seen);
            tokio::select! {
                done = &mut work => return done,
                stored = update => {
                    if let Err(error) = stored {
                        eprintln!("[agents] {agent} is busy but could not say so: {error}");
                    }
                }
            }
        }
        work.await
    }

    /// Stores an event that arrived from outside, before the caller confirms its receipt.
    ///
    /// # Errors
    /// Returns an error when the event is not valid or could not be stored.
    pub async fn publish(&self, publisher: AgentName, events: &[NewEvent]) -> Result<(), String> {
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await?;
        let stored = async {
            client.simple_query("BEGIN").await?;
            for event in events {
                store::publish(&mut client, publisher, event, None, 0).await?;
            }
            client.simple_query("COMMIT").await
        }
        .await;
        match stored {
            Ok(_) => {
                PgWireClient::checkin_pooled(&self.cfg, client).await;
                self.wake.notify_waiters();
                Ok(())
            }
            Err(error) => {
                let _ = client.terminate().await;
                Err(error)
            }
        }
    }

    async fn now_s(&self, client: &mut PgWireClient) -> Result<i64, String> {
        let rows = client
            .simple_query("SELECT floor(extract(epoch FROM clock_timestamp()))::bigint")
            .await?
            .rows;
        let now: i64 = rows
            .first()
            .and_then(|row| cell(row, 0).parse().ok())
            .ok_or_else(|| String::from("database_clock_invalid"))?;
        Ok(now + self.clock_offset_s)
    }

    /// Lets one agent handle one event. Returns false when no event is ready.
    pub(crate) async fn run_next(&self) -> Result<bool, String> {
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await?;
        client.simple_query("BEGIN").await?;
        let claimed = match store::claim(&mut client).await {
            Ok(Some(claimed)) => claimed,
            Ok(None) => {
                client.simple_query("COMMIT").await?;
                PgWireClient::checkin_pooled(&self.cfg, client).await;
                return Ok(false);
            }
            Err(error) => {
                let _ = client.terminate().await;
                return Err(error);
            }
        };
        let (agent, seq) = (claimed.agent, claimed.event.seq);
        // A separate task, so a panic in one handler is recorded like any other failure.
        let runtime = self.clone();
        let handled = tokio::spawn(async move {
            let outcome = runtime.handle(&mut client, &claimed).await;
            if outcome.is_ok() {
                PgWireClient::checkin_pooled(&runtime.cfg, client).await;
            } else {
                let _ = client.terminate().await;
            }
            outcome
        })
        .await
        .unwrap_or_else(|_| Err(String::from("handler_panicked")));
        if let Err(error) = handled {
            eprintln!("[agents] {agent} could not handle event {seq}: {error}");
            let mut client = PgWireClient::checkout_pooled(&self.cfg).await?;
            store::record_failure(&mut client, agent, seq, &error).await?;
            PgWireClient::checkin_pooled(&self.cfg, client).await;
        } else {
            self.wake.notify_waiters();
        }
        Ok(true)
    }

    async fn handle(&self, client: &mut PgWireClient, claimed: &Claimed) -> Result<(), String> {
        let now_s = self.now_s(client).await?;
        let mut tx = AgentTx::new(client, claimed.agent, now_s, Arc::clone(&self.ports)).caused_by(claimed);
        agents::on_event(&mut tx, &claimed.event).await?;
        store::complete(client, claimed.agent, claimed.event.seq).await?;
        client.simple_query("COMMIT").await.map(|_| ())
    }

    /// Runs the scheduled work of one agent whose turn has come.
    async fn tick_next(&self) -> Result<bool, String> {
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await?;
        client.simple_query("BEGIN").await?;
        let names: Vec<String> = SPECS.iter().map(|spec| format!("('{}')", spec.name)).collect();
        client
            .simple_query(&format!(
                "INSERT INTO agent_runtime (agent) VALUES {} ON CONFLICT DO NOTHING",
                names.join(", ")
            ))
            .await?;
        let rows = client
            .simple_query(
                // The lease lets another replica take over when this process stops.
                "UPDATE agent_runtime SET next_tick_at = clock_timestamp() + interval '60 seconds' \
                 WHERE agent = (SELECT agent FROM agent_runtime \
                   WHERE next_tick_at <= statement_timestamp() \
                   ORDER BY next_tick_at LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING agent, last_seen_at::text",
            )
            .await?
            .rows;
        client.simple_query("COMMIT").await?;
        let Some(agent) = rows.first().and_then(|row| AgentName::parse(cell(row, 0))) else {
            PgWireClient::checkin_pooled(&self.cfg, client).await;
            return Ok(false);
        };
        let seen_before = Some(cell(&rows[0], 1)).filter(|at| !at.is_empty()).map(str::to_string);
        client.simple_query("BEGIN").await?;
        let outcome = self.while_seen(agent, BEAT, self.tick(&mut client, agent)).await;
        if outcome.is_ok() {
            PgWireClient::checkin_pooled(&self.cfg, client).await;
        } else {
            let _ = client.terminate().await;
        }
        if let Err(error) = outcome {
            eprintln!("[agents] scheduled work of {agent} failed: {error}");
            let error: String = error.chars().take(400).collect();
            // Work that failed is no sign of life, even when it took long.
            let seen = seen_before.map_or_else(|| String::from("NULL"), |at| format!("'{at}'::timestamptz"));
            PgWireClient::query_once(
                &self.cfg,
                &format!(
                    "UPDATE agent_runtime SET last_error = {}, last_error_at = clock_timestamp(), \
                     last_seen_at = {seen}, next_tick_at = clock_timestamp() + interval '30 seconds' \
                     WHERE agent = '{agent}'",
                    fdai_http_runtime::pg_adapter::pg_quote_literal(&error)
                ),
            )
            .await?;
        }
        Ok(true)
    }

    async fn tick(&self, client: &mut PgWireClient, agent: AgentName) -> Result<(), String> {
        let own = client
            .simple_query(&format!(
                "SELECT pg_try_advisory_xact_lock(hashtext('agent-tick:{agent}'))::text"
            ))
            .await?
            .rows;
        if own.first().is_none_or(|row| cell(row, 0) != "true") {
            return client.simple_query("COMMIT").await.map(|_| ());
        }
        let now_s = self.now_s(client).await?;
        let mut tx = AgentTx::new(client, agent, now_s, Arc::clone(&self.ports));
        let next_s = agents::on_tick(&mut tx).await?;
        client
            .simple_query(&format!(
                "UPDATE agent_runtime SET last_seen_at = clock_timestamp(), \
                 next_tick_at = clock_timestamp() + interval '{next_s} seconds' WHERE agent = '{agent}'; \
                 COMMIT"
            ))
            .await
            .map(|_| ())
    }

    pub(crate) async fn changed_resources(&self) -> Result<Vec<ChangeMark>, String> {
        let rows = PgWireClient::query_once(
            &self.cfg,
            "SELECT substr(key, 7), updated_at::text FROM agent_state \
             WHERE agent = 'Forseti' AND starts_with(key, 'dirty:') ORDER BY updated_at LIMIT 500",
        )
        .await?
        .rows;
        Ok(rows
            .iter()
            .map(|row| ChangeMark {
                resource_id: cell(row, 0).to_string(),
                marked_at: cell(row, 1).to_string(),
            })
            .collect())
    }

    /// Removes the marks that a finished check covers. A newer change keeps its mark.
    pub(crate) async fn clear_changed(&self, marks: &[ChangeMark]) -> Result<(), String> {
        if marks.is_empty() {
            return Ok(());
        }
        let values: Vec<String> = marks
            .iter()
            .map(|mark| {
                format!(
                    "({}, '{}'::timestamptz)",
                    fdai_http_runtime::pg_adapter::pg_quote_literal(&format!(
                        "dirty:{}",
                        mark.resource_id
                    )),
                    mark.marked_at
                )
            })
            .collect();
        PgWireClient::query_once(
            &self.cfg,
            &format!(
                "DELETE FROM agent_state s USING (VALUES {}) AS checked(key, at) \
                 WHERE s.agent = 'Forseti' AND s.key = checked.key AND s.updated_at = checked.at",
                values.join(", ")
            ),
        )
        .await
        .map(|_| ())
    }

    /// The state of every agent, read from the database that all replicas share.
    pub(crate) async fn status(&self) -> Result<Value, String> {
        let rows = PgWireClient::query_once(
            &self.cfg,
            "SELECT r.agent, \
               COALESCE(extract(epoch FROM clock_timestamp() - r.last_seen_at)::bigint, -1), \
               r.events_handled, \
               (SELECT count(*) FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'pending'), \
               (SELECT count(*) FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'dead'), \
               COALESCE(r.last_error, ''), \
               COALESCE(to_char(r.last_event_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
             FROM agent_runtime r",
        )
        .await?
        .rows;
        Ok(status_json(&rows))
    }
}

/// An agent is active only when it ran recently and has not set events aside.
fn status_json(rows: &store::Rows) -> Value {
    let agents: Vec<Value> = SPECS
        .iter()
        .map(|spec| {
            let row = rows.iter().find(|row| cell(row, 0) == spec.name.as_str());
            let number =
                |index| row.and_then(|row| cell(row, index).parse::<i64>().ok()).unwrap_or(0);
            let age = row.map_or(-1, |_| number(1));
            let state = if !(0..=STALE_AFTER_S).contains(&age) {
                "stopped"
            } else if number(4) > 0 {
                "degraded"
            } else {
                "active"
            };
            json!({
                "agent": spec.name.as_str(),
                "layer": spec.layer,
                "role": spec.role,
                "state": state,
                "owns": spec.owns,
                "subscribes": spec.subscribes,
                "seconds_since_last_run": age,
                "events_handled": number(2),
                "events_waiting": number(3),
                "events_failed": number(4),
                "last_error": row.map_or("", |row| cell(row, 5)),
                "last_event_at": row.map_or("", |row| cell(row, 6)),
            })
        })
        .collect();
    let named = |active: bool| -> Vec<&Value> {
        agents
            .iter()
            .filter(|agent| (agent["state"] != "stopped") == active)
            .map(|agent| &agent["agent"])
            .collect()
    };
    json!({
        "active_agents": named(true),
        "not_running_agents": named(false),
        "total_active_event_agents": named(true).len(),
        "agents": agents,
    })
}

pub fn build_agent_runtime_routes(runtime: Option<AgentRuntime>) -> Router {
    Router::new()
        .route("/internal/pantheon/roster", get(get_roster))
        .with_state(runtime.clone())
        .merge(controls::routes(runtime))
}

async fn get_roster(State(runtime): State<Option<AgentRuntime>>) -> Response {
    let status = match runtime {
        Some(runtime) => runtime.status().await,
        None => Ok(status_json(&Vec::new())),
    };
    match status {
        Ok(status) => fdai_http_runtime::json_no_store(StatusCode::OK, status),
        Err(_) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "agent_status_unavailable"}),
        ),
    }
}
