//! Keyless Live Azure Inventory Observer (`Heimdall` -> PostgreSQL `ontology_resource`).
//!
//! Strictly read-only Azure Resource Graph collector that observes subscriptions,
//! resource groups (`ResourceContainers`), ARM resources (`Resources`, including nested
//! VNet subnets), and RBAC role assignments (`AuthorizationResources`) using
//! `fdai_http_runtime::KeylessAzureAdapter` (Managed Identity / Workload Identity / Azure CLI).
//!
//! Projects records into CSP-neutral IDs (`scope-<sha256[:16]>/resource-group/...`) and
//! canonical `resource-types.yaml` types, then persists deltas atomically to PostgreSQL
//! (`ontology_resource`, `ontology_link`, `inventory_observation_journal`, `state_kv`)
//! under `fdai.ontology_writer_protocol = '2'`.
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::State,
    http::{header, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::stream;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_close_bitemporal_topology_edges_sql, build_insert_bitemporal_topology_edge_sql,
    BitemporalTopologyEdgeRecord,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, KeylessAzureAdapter};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, RwLock};

pub const AZURE_ARM_BASE_URL: &str = "https://management.azure.com";
pub const AZURE_ARM_RESOURCE_SCOPE: &str = "https://management.azure.com/";
pub const OBSERVER_SOURCE_IDENTITY: &str = "fdai.delivery.azure_inventory_observer";
pub const OBSERVER_STATUS_KV_KEY: &str = "inventory-observer:latest-status";
pub const DEFAULT_FAST_OBSERVE_INTERVAL_SECS: u64 = 5;
const MIN_FAST_OBSERVE_INTERVAL_SECS: u64 = 3;
const MAX_FAST_OBSERVE_INTERVAL_SECS: u64 = 60;
pub const DEFAULT_SYNC_INTERVAL_SECS: u64 = 60;
const MIN_SYNC_INTERVAL_SECS: u64 = 15;
const MAX_SYNC_INTERVAL_SECS: u64 = 3_600;
const ARG_PAGE_SIZE: usize = 1_000;
const ARG_MAX_PAGES: usize = 32;
const ARM_LIST_MAX_PAGES: usize = 64;
const TOKEN_CACHE_TTL: Duration = Duration::from_secs(45 * 60);
const SSE_BROADCAST_CAPACITY: usize = 128;
const MAX_RECENT_CYCLES: usize = 24;
const MAX_ARM_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const ARM_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_PROPS_BYTES: usize = 65_536;

const RESOURCE_TYPES_YAML: &str =
    include_str!("../../../rule-catalog/vocabulary/resource-types.yaml");

const RESOURCE_CONTAINERS_KQL: &str = concat!(
    "ResourceContainers ",
    "| where type =~ 'microsoft.resources/subscriptions' ",
    "or type =~ 'microsoft.resources/subscriptions/resourcegroups' ",
    "| project id, name, type, location, subscriptionId, resourceGroup, properties, tags"
);

const RESOURCES_KQL: &str = concat!(
    "Resources ",
    "| project id, name, type, kind, location, subscriptionId, resourceGroup, properties, tags, sku, identity"
);

const AUTHORIZATION_RESOURCES_KQL: &str = concat!(
    "AuthorizationResources ",
    "| where type =~ 'microsoft.authorization/roleassignments' ",
    "| project id, name, type, subscriptionId, resourceGroup, properties"
);

#[allow(dead_code)]
pub const RESOURCE_CHANGES_DELTA_KQL: &str = concat!(
    "resourcechanges ",
    "| extend changeTime = todatetime(properties.changeAttributes.timestamp), ",
    "targetResourceId = tostring(properties.targetResourceId), ",
    "changeType = tostring(properties.changeType) ",
    "| where changeTime > ago(20m) ",
    "| project changeTime, targetResourceId, changeType, subscriptionId, resourceGroup"
);

/// Resource types that are nested sub-resources or populated by specialized collectors
/// rather than the top-level ARG `Resources` table. Never tombstone these from a
/// `Resources`-only completeness pass.
const NON_TOP_LEVEL_RESOURCE_TYPES: &[&str] = &[
    "subscription",
    "resource-group",
    "authorization.role-assignment",
    "network.subnet",
    "network.private-dns-zone-group",
    "network.private-dns-zone-link",
    "kubernetes-node-pool",
    "llm-model-deployment",
    "compute.vm-extension",
    "compute.vm-run-command",
];

#[derive(Clone, Debug)]
struct ResourceTypeRule {
    neutral_id: String,
    kind_tokens: Vec<String>,
}

static ARM_TYPE_CATALOG: OnceLock<HashMap<String, Vec<ResourceTypeRule>>> = OnceLock::new();

fn arm_type_catalog() -> &'static HashMap<String, Vec<ResourceTypeRule>> {
    ARM_TYPE_CATALOG.get_or_init(|| parse_resource_types_yaml(RESOURCE_TYPES_YAML))
}

fn parse_inline_yaml_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    inner
        .split(',')
        .map(|tok| tok.trim().trim_matches('"').trim_matches('\'').to_ascii_lowercase())
        .filter(|tok| !tok.is_empty())
        .collect()
}

fn parse_resource_types_yaml(yaml: &str) -> HashMap<String, Vec<ResourceTypeRule>> {
    let mut map: HashMap<String, Vec<ResourceTypeRule>> = HashMap::new();
    let mut in_types = false;
    let mut current_id: Option<String> = None;
    let mut current_arm: Option<String> = None;
    let mut current_kinds: Vec<String> = Vec::new();

    let flush = |map: &mut HashMap<String, Vec<ResourceTypeRule>>,
                 id: &mut Option<String>,
                 arm: &mut Option<String>,
                 kinds: &mut Vec<String>| {
        if let (Some(nid), Some(arm_type)) = (id.take(), arm.take()) {
            let key = arm_type.to_ascii_lowercase();
            map.entry(key).or_default().push(ResourceTypeRule {
                neutral_id: nid,
                kind_tokens: std::mem::take(kinds),
            });
        } else {
            id.take();
            arm.take();
            kinds.clear();
        }
    };

    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !raw_line.starts_with(' ') && trimmed == "types:" {
            in_types = true;
            continue;
        }
        if !in_types {
            continue;
        }
        if !raw_line.starts_with(' ') {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("- id:") {
            flush(&mut map, &mut current_id, &mut current_arm, &mut current_kinds);
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                current_id = Some(String::from(val));
            }
        } else if let Some(rest) = trimmed.strip_prefix("azure_arm_type:") {
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() && !val.eq_ignore_ascii_case("null") {
                current_arm = Some(String::from(val));
            }
        } else if let Some(rest) = trimmed.strip_prefix("azure_kind_tokens:") {
            current_kinds = parse_inline_yaml_list(rest);
        }
    }
    flush(&mut map, &mut current_id, &mut current_arm, &mut current_kinds);
    map
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LaneCycleRecord {
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub lane: String,
    #[serde(default)]
    pub completed_at: String,
    #[serde(default)]
    pub completed_epoch_ms: i64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub subscriptions_observed: usize,
    #[serde(default)]
    pub observed_resources_count: usize,
    #[serde(default)]
    pub observed_resource_groups_count: usize,
    #[serde(default)]
    pub inserted_count: usize,
    #[serde(default)]
    pub updated_count: usize,
    #[serde(default)]
    pub deleted_count: usize,
    #[serde(default)]
    pub delta_total: usize,
    #[serde(default)]
    pub db_azure_resources_total: Option<i64>,
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObserverLanesSnapshot {
    #[serde(default)]
    pub arm_fast: Option<LaneCycleRecord>,
    #[serde(default)]
    pub arg_deep: Option<LaneCycleRecord>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryObserverSnapshot {
    pub enabled: bool,
    pub fast_interval_secs: u64,
    pub interval_secs: u64,
    pub last_sync_lane: String,
    pub running: bool,
    #[serde(default)]
    pub cycle_seq: u64,
    #[serde(default)]
    pub last_duration_ms: u64,
    pub last_started_at: Option<String>,
    pub last_completed_at: Option<String>,
    pub last_started_epoch_ms: Option<i64>,
    pub last_completed_epoch_ms: Option<i64>,
    pub last_status: String,
    pub last_error: Option<String>,
    pub subscriptions_observed: usize,
    pub observed_resources_count: usize,
    pub observed_resource_groups_count: usize,
    pub observed_role_assignments_count: usize,
    pub inserted_count: usize,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub links_upserted_count: usize,
    pub journal_entries_written: usize,
    pub db_azure_resources_total: Option<i64>,
    pub db_resource_groups_total: Option<i64>,
    #[serde(default)]
    pub lanes: ObserverLanesSnapshot,
    #[serde(default)]
    pub recent_cycles: Vec<LaneCycleRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InventoryStreamEvent {
    pub event_kind: String,
    pub lane: String,
    pub emitted_at: String,
    pub delta_total: usize,
    pub snapshot: InventoryObserverSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObserverConfig {
    pub enabled: bool,
    pub database_url: Option<String>,
    pub subscription_ids: Vec<String>,
    pub fast_interval_secs: u64,
    pub interval_secs: u64,
    pub arm_base_url: String,
    pub allow_loopback_test: bool,
}

impl ObserverConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = std::env::var("FDAI_AZURE_INVENTORY_OBSERVER_ENABLED")
            .ok()
            .map(|v| {
                let low = v.trim().to_ascii_lowercase();
                !matches!(low.as_str(), "0" | "false" | "off" | "no" | "disabled")
            })
            .unwrap_or(true);

        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let mut subscription_ids = Vec::new();
        for key in [
            "FDAI_AZURE_SUBSCRIPTION_IDS",
            "FDAI_AZURE_SUBSCRIPTION_ID",
            "AZURE_SUBSCRIPTION_ID",
        ] {
            if let Ok(raw) = std::env::var(key) {
                for item in raw.split([',', ';', ' ']) {
                    let trimmed = item.trim();
                    if !trimmed.is_empty() && !subscription_ids.iter().any(|s| s == trimmed) {
                        subscription_ids.push(String::from(trimmed));
                    }
                }
                if !subscription_ids.is_empty() {
                    break;
                }
            }
        }

        let fast_interval_secs = std::env::var("FDAI_AZURE_FAST_OBSERVE_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_FAST_OBSERVE_INTERVAL_SECS)
            .clamp(MIN_FAST_OBSERVE_INTERVAL_SECS, MAX_FAST_OBSERVE_INTERVAL_SECS);

        let interval_secs = std::env::var("FDAI_AZURE_INVENTORY_SYNC_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_SYNC_INTERVAL_SECS)
            .clamp(MIN_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS);

        let arm_base_url = std::env::var("FDAI_AZURE_ARM_BASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(AZURE_ARM_BASE_URL));

        Self {
            enabled,
            database_url,
            subscription_ids,
            fast_interval_secs,
            interval_secs,
            arm_base_url,
            allow_loopback_test: false,
        }
    }
}

#[derive(Clone)]
struct CachedArmToken {
    token: String,
    acquired_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncLane {
    /// Strong-consistency ARM Control Plane direct list (`resourcegroups` + `resources`, ~5s).
    ArmFast,
    /// Full Azure Resource Graph scan (`ResourceContainers` + `Resources` + nested subnets + `AuthorizationResources`).
    ArgDeep,
}

impl SyncLane {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ArmFast => "arm-fast",
            Self::ArgDeep => "arg-deep",
        }
    }
}

type SubscriptionsCache = Arc<RwLock<Option<(Instant, Vec<String>)>>>;

#[derive(Clone)]
pub struct AzureInventoryObserverState {
    pub config: Arc<ObserverConfig>,
    pub snapshot: Arc<RwLock<InventoryObserverSnapshot>>,
    sync_in_flight: Arc<AtomicBool>,
    token_cache: Arc<RwLock<Option<CachedArmToken>>>,
    subscriptions_cache: SubscriptionsCache,
    events_tx: broadcast::Sender<InventoryStreamEvent>,
}

impl AzureInventoryObserverState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(ObserverConfig::from_env())
    }

    #[must_use]
    pub fn new(config: ObserverConfig) -> Self {
        let initial = InventoryObserverSnapshot {
            enabled: config.enabled && config.database_url.is_some(),
            fast_interval_secs: config.fast_interval_secs,
            interval_secs: config.interval_secs,
            last_sync_lane: String::from("none"),
            last_status: if !config.enabled {
                String::from("disabled")
            } else if config.database_url.is_none() {
                String::from("unconfigured_database_url")
            } else {
                String::from("initialized")
            },
            ..InventoryObserverSnapshot::default()
        };
        let (events_tx, _) = broadcast::channel(SSE_BROADCAST_CAPACITY);
        Self {
            config: Arc::new(config),
            snapshot: Arc::new(RwLock::new(initial)),
            sync_in_flight: Arc::new(AtomicBool::new(false)),
            token_cache: Arc::new(RwLock::new(None)),
            subscriptions_cache: Arc::new(RwLock::new(None)),
            events_tx,
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<InventoryStreamEvent> {
        self.events_tx.subscribe()
    }

    async fn acquire_cached_arm_token(&self, force_refresh: bool) -> Result<String, String> {
        if !force_refresh {
            if let Some(cached) = self.token_cache.read().await.as_ref() {
                if cached.acquired_at.elapsed() < TOKEN_CACHE_TTL {
                    return Ok(cached.token.clone());
                }
            }
        }
        let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
        let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
        let token = adapter
            .acquire_bearer_token(AZURE_ARM_RESOURCE_SCOPE, imds_override.as_deref())
            .await?;
        *self.token_cache.write().await = Some(CachedArmToken {
            token: token.clone(),
            acquired_at: Instant::now(),
        });
        Ok(token)
    }

    async fn resolve_subscriptions(&self, arm_base: &str, token: &str) -> Result<Vec<String>, String> {
        if !self.config.subscription_ids.is_empty() {
            return Ok(self.config.subscription_ids.clone());
        }
        if let Some((ts, subs)) = self.subscriptions_cache.read().await.as_ref() {
            if ts.elapsed() < Duration::from_secs(300) && !subs.is_empty() {
                return Ok(subs.clone());
            }
        }
        let subs = discover_enabled_subscriptions(arm_base, token).await?;
        if !subs.is_empty() {
            *self.subscriptions_cache.write().await = Some((Instant::now(), subs.clone()));
        }
        Ok(subs)
    }

    pub async fn run_sync_once(&self) -> Result<InventoryObserverSnapshot, String> {
        self.run_sync_lane(SyncLane::ArgDeep).await
    }

    pub async fn run_fast_sync_once(&self) -> Result<InventoryObserverSnapshot, String> {
        self.run_sync_lane(SyncLane::ArmFast).await
    }

    pub async fn run_sync_lane(&self, lane: SyncLane) -> Result<InventoryObserverSnapshot, String> {
        if self
            .sync_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(self.snapshot.read().await.clone());
        }
        let _guard = SyncFlightGuard(&self.sync_in_flight);

        let started_ms = current_unix_ms();
        let started_iso = format_utc_rfc3339_now();
        let prev_seed = {
            let mut s = self.snapshot.write().await;
            s.running = true;
            s.last_sync_lane = String::from(lane.as_str());
            s.last_started_epoch_ms = Some(started_ms);
            s.last_started_at = Some(started_iso);
            s.last_status = String::from("running");
            s.last_error = None;
            TelemetrySeed {
                started_ms,
                cycle_seq: s.cycle_seq,
                lanes: s.lanes.clone(),
                recent_cycles: s.recent_cycles.clone(),
            }
        };

        let outcome = self.execute_lane_with_retry(lane, &prev_seed).await;
        let completed_ms = current_unix_ms();
        let completed_iso = format_utc_rfc3339_now();

        match outcome {
            Ok(report) => {
                let delta_total =
                    report.inserted_count + report.updated_count + report.deleted_count;
                let snap = {
                    let mut s = self.snapshot.write().await;
                    s.running = false;
                    s.last_sync_lane = String::from(lane.as_str());
                    s.cycle_seq = report.cycle_seq;
                    s.last_duration_ms = report.duration_ms;
                    s.last_completed_epoch_ms = Some(completed_ms);
                    s.last_completed_at = Some(completed_iso.clone());
                    s.last_status = String::from("ok");
                    s.last_error = None;
                    s.subscriptions_observed = report.subscriptions_observed;
                    s.observed_resources_count = report.observed_resources_count;
                    s.observed_resource_groups_count = report.observed_resource_groups_count;
                    if lane == SyncLane::ArgDeep {
                        s.observed_role_assignments_count = report.observed_role_assignments_count;
                    }
                    s.inserted_count = report.inserted_count;
                    s.updated_count = report.updated_count;
                    s.deleted_count = report.deleted_count;
                    s.links_upserted_count = report.links_upserted_count;
                    s.journal_entries_written = report.journal_entries_written;
                    s.db_azure_resources_total = Some(report.db_azure_resources_total);
                    s.db_resource_groups_total = Some(report.db_resource_groups_total);
                    s.lanes = report.lanes.clone();
                    s.recent_cycles = report.recent_cycles.clone();
                    s.clone()
                };
                let event_kind = if delta_total > 0 {
                    String::from("inventory_delta")
                } else {
                    String::from("pulse")
                };
                let _ = self.events_tx.send(InventoryStreamEvent {
                    event_kind,
                    lane: String::from(lane.as_str()),
                    emitted_at: completed_iso,
                    delta_total,
                    snapshot: snap.clone(),
                });
                Ok(snap)
            }
            Err(err) => {
                let snap = {
                    let mut s = self.snapshot.write().await;
                    s.running = false;
                    s.last_sync_lane = String::from(lane.as_str());
                    s.last_completed_epoch_ms = Some(completed_ms);
                    s.last_completed_at = Some(completed_iso.clone());
                    s.last_status = String::from("error");
                    s.last_error = Some(err.clone());
                    s.clone()
                };
                let _ = self.events_tx.send(InventoryStreamEvent {
                    event_kind: String::from("error"),
                    lane: String::from(lane.as_str()),
                    emitted_at: completed_iso,
                    delta_total: 0,
                    snapshot: snap,
                });
                Err(err)
            }
        }
    }

    async fn execute_lane_with_retry(
        &self,
        lane: SyncLane,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, String> {
        let token = self.acquire_cached_arm_token(false).await?;
        let first = match lane {
            SyncLane::ArmFast => self.execute_arm_fast_cycle(&token, seed).await,
            SyncLane::ArgDeep => self.execute_arg_deep_cycle(&token, seed).await,
        };
        match first {
            Err(err) if err.contains("ARM HTTP 401") => {
                let refreshed = self.acquire_cached_arm_token(true).await?;
                match lane {
                    SyncLane::ArmFast => self.execute_arm_fast_cycle(&refreshed, seed).await,
                    SyncLane::ArgDeep => self.execute_arg_deep_cycle(&refreshed, seed).await,
                }
            }
            other => other,
        }
    }

    pub fn spawn_background_loop(&self) {
        if !self.config.enabled || self.config.database_url.is_none() {
            return;
        }
        let state = self.clone();
        let fast_interval = Duration::from_secs(self.config.fast_interval_secs);
        let deep_interval = Duration::from_secs(self.config.interval_secs);
        tokio::spawn(async move {
            let mut last_deep = Instant::now()
                .checked_sub(deep_interval)
                .unwrap_or_else(Instant::now);
            loop {
                // Always run strong-consistency ARM fast lane first so newly created/deleted
                // resource groups and resources appear immediately without ARG indexing lag.
                let fast_had_delta = match state.run_sync_lane(SyncLane::ArmFast).await {
                    Ok(snap) => {
                        let delta = snap.inserted_count + snap.updated_count + snap.deleted_count;
                        if delta > 0 {
                            eprintln!(
                                "[azure-inventory-observer] arm-fast delta: subs={} rgs={} +{} ~{} -{} db_total={:?}",
                                snap.subscriptions_observed,
                                snap.observed_resource_groups_count,
                                snap.inserted_count,
                                snap.updated_count,
                                snap.deleted_count,
                                snap.db_azure_resources_total
                            );
                        }
                        delta > 0
                    }
                    Err(err) => {
                        eprintln!("[azure-inventory-observer] arm-fast error: {err}");
                        false
                    }
                };

                if last_deep.elapsed() >= deep_interval || fast_had_delta {
                    match state.run_sync_lane(SyncLane::ArgDeep).await {
                        Ok(snap) => {
                            last_deep = Instant::now();
                            let delta =
                                snap.inserted_count + snap.updated_count + snap.deleted_count;
                            if delta > 0 {
                                eprintln!(
                                    "[azure-inventory-observer] arg-deep delta: subs={} observed={} (rgs={}) +{} ~{} -{} db_total={:?}",
                                    snap.subscriptions_observed,
                                    snap.observed_resources_count,
                                    snap.observed_resource_groups_count,
                                    snap.inserted_count,
                                    snap.updated_count,
                                    snap.deleted_count,
                                    snap.db_azure_resources_total
                                );
                            }
                        }
                        Err(err) => {
                            last_deep = Instant::now();
                            eprintln!("[azure-inventory-observer] arg-deep error: {err}");
                        }
                    }
                }

                tokio::time::sleep(fast_interval).await;
            }
        });
    }
}

struct SyncFlightGuard<'a>(&'a AtomicBool);
impl Drop for SyncFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn build_inventory_observer_routes(state: AzureInventoryObserverState) -> Router {
    Router::new()
        .route("/internal/inventory/observer/status", get(handle_observer_status))
        .route("/internal/inventory/observer/sync", post(handle_observer_sync))
        .route("/internal/inventory/observer/stream", get(handle_observer_stream))
        .with_state(state)
}

/// Compute Higher-Order Thought (HOT) coverage, freshness, and lineage health for the
/// Azure Inventory Observer (`Heimdall`, `execution_authority = false`).
#[must_use]
pub fn compute_inventory_observer_hot_health(
    snap: &InventoryObserverSnapshot,
    now_epoch_ms: i64,
) -> fdai_domain_core::higher_order_monitor::HotObserverHealthContract {
    let active_poll_raw = if snap.fast_interval_secs > 0 && snap.interval_secs > 0 {
        snap.fast_interval_secs.min(snap.interval_secs)
    } else if snap.fast_interval_secs > 0 {
        snap.fast_interval_secs
    } else {
        snap.interval_secs
    };
    let poll_secs = active_poll_raw.max(30) as f64;
    let future_skew = snap
        .last_completed_epoch_ms
        .is_some_and(|ms| ms > now_epoch_ms.saturating_add(5_000));
    let last_age_secs = snap
        .last_completed_epoch_ms
        .map(|ms| ((now_epoch_ms - ms) as f64) / 1000.0);
    let elapsed_secs = if snap.cycle_seq == 0 {
        0.0
    } else {
        (snap.cycle_seq as f64) * poll_secs
    };
    let failed_cycles = snap
        .recent_cycles
        .iter()
        .filter(|c| !c.status.eq_ignore_ascii_case("ok") && !c.status.eq_ignore_ascii_case("healthy"))
        .count() as f64;
    let total_recent = snap.recent_cycles.len() as f64;
    let covered_secs = if elapsed_secs <= 0.0 {
        0.0
    } else if total_recent > 0.0 {
        let ok_ratio = ((total_recent - failed_cycles) / total_recent).clamp(0.0, 1.0);
        elapsed_secs * ok_ratio
    } else if snap.last_error.is_none() && snap.cycle_seq > 0 {
        elapsed_secs
    } else {
        0.0
    };
    let lineage_valid = !future_skew
        && snap
            .last_completed_epoch_ms
            .is_none_or(|c| snap.last_started_epoch_ms.is_none_or(|s| c >= s));
    fdai_domain_core::higher_order_monitor::evaluate_observer_hot_health(
        "azure-inventory-observer",
        elapsed_secs,
        covered_secs,
        last_age_secs,
        poll_secs,
        snap.last_error.is_some(),
        snap.observed_resources_count as u64,
        1,
        lineage_valid,
        !snap.enabled,
    )
}

async fn handle_observer_status(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    let snap = state.snapshot.read().await.clone();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let hot_health = compute_inventory_observer_hot_health(&snap, now_ms);
    let mut payload = serde_json::to_value(&snap).unwrap_or_else(|_| json!({}));
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            String::from("hot_health"),
            serde_json::to_value(&hot_health).unwrap_or_else(|_| json!({})),
        );
    }
    (StatusCode::OK, Json(payload))
}

async fn handle_observer_sync(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    match state.run_fast_sync_once().await {
        Ok(snap) => (StatusCode::OK, Json(json!({ "ok": true, "snapshot": snap }))),
        Err(err) => {
            let snap = state.snapshot.read().await.clone();
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "ok": false, "error": err, "snapshot": snap })),
            )
        }
    }
}

async fn handle_observer_stream(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    let initial = state.snapshot.read().await.clone();
    let initial_ev = InventoryStreamEvent {
        event_kind: String::from("snapshot"),
        lane: initial.last_sync_lane.clone(),
        emitted_at: format_utc_rfc3339_now(),
        delta_total: 0,
        snapshot: initial,
    };
    let rx = state.subscribe();
    let sse_stream = stream::unfold(
        (Some(initial_ev), rx),
        |(mut first, mut rx)| async move {
            if let Some(ev) = first.take() {
                let data = serde_json::to_string(&ev).unwrap_or_else(|_| String::from("{}"));
                let sse_ev = Event::default().event(ev.event_kind).data(data);
                return Some((Ok::<Event, Infallible>(sse_ev), (None, rx)));
            }
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let data =
                            serde_json::to_string(&ev).unwrap_or_else(|_| String::from("{}"));
                        let sse_ev = Event::default().event(ev.event_kind).data(data);
                        return Some((Ok::<Event, Infallible>(sse_ev), (None, rx)));
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        },
    );
    (
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Sse::new(sse_stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    )
}

/// Fail-closed ARM endpoint allowlist (SSRF defense).
pub fn validate_arm_base_url(
    base_url: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_ARM_BASE_URL) {
        return Ok(String::from(AZURE_ARM_BASE_URL));
    }
    if allow_loopback_test
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://[::1]:"))
    {
        return Ok(String::from(trimmed));
    }
    Err("ARM base URL rejected: only https://management.azure.com is allowed")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut hex = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

#[must_use]
pub fn scope_prefix_for_subscription(subscription_id: &str) -> String {
    let normalized = subscription_id.trim().to_ascii_lowercase();
    let hex = sha256_hex(normalized.as_bytes());
    let prefix = hex.get(..16).unwrap_or(&hex);
    format!("scope-{prefix}")
}

fn extract_subscription_from_arm_id(arm_id: &str) -> String {
    let mut parts = arm_id
        .trim()
        .trim_matches('/')
        .split('/')
        .filter(|p| !p.is_empty());
    match (parts.next(), parts.next()) {
        (Some(first), Some(sub)) if first.eq_ignore_ascii_case("subscriptions") => {
            sub.to_ascii_lowercase()
        }
        _ => String::from("unknown"),
    }
}

/// Fold an Azure ARM resource path into FDAI's canonical CSP-neutral resource ID.
#[must_use]
pub fn to_neutral_id(arm_id: &str) -> String {
    let trimmed = arm_id.trim();
    let sub = extract_subscription_from_arm_id(trimmed);
    let scope_prefix = scope_prefix_for_subscription(&sub);
    let lower = trimmed.to_ascii_lowercase();
    let marker = "/resourcegroups/";
    if let Some(idx) = lower.find(marker) {
        let after = &lower[idx + marker.len()..];
        let after_trimmed = after.trim_end_matches('/');
        return format!("{scope_prefix}/resource-group/{after_trimmed}");
    }
    let parts: Vec<&str> = lower
        .trim_matches('/')
        .split('/')
        .filter(|p| !p.is_empty())
        .collect();
    let suffix = if parts.first().copied() == Some("subscriptions") {
        if parts.len() > 2 {
            parts[2..].join("/")
        } else {
            String::new()
        }
    } else {
        parts.join("/")
    };
    if suffix.is_empty() {
        scope_prefix
    } else {
        format!("{scope_prefix}/{suffix}")
    }
}

/// Return the canonical containment parent ID for an ARM resource ID.
#[must_use]
pub fn parent_neutral_id(arm_id: &str) -> Option<String> {
    let trimmed = arm_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let marker = "/resourcegroups/";
    let idx = lower.find(marker)?;
    let after_marker = idx + marker.len();
    let remainder = &lower[after_marker..];
    if let Some(rel_slash) = remainder.find('/') {
        let rg_arm = &trimmed[..after_marker + rel_slash];
        Some(to_neutral_id(rg_arm))
    } else {
        let sub = extract_subscription_from_arm_id(trimmed);
        Some(scope_prefix_for_subscription(&sub))
    }
}

/// Resolve an Azure ARM provider type (+ optional `kind`) to FDAI's canonical CSP-neutral type.
#[must_use]
pub fn resolve_neutral_resource_type(arm_type: &str, kind: &str) -> String {
    let norm_arm = arm_type.trim().to_ascii_lowercase();
    if norm_arm == "microsoft.resources/subscriptions/resourcegroups"
        || norm_arm == "microsoft.resources/resourcegroups"
    {
        return String::from("resource-group");
    }
    if norm_arm == "microsoft.resources/subscriptions" {
        return String::from("subscription");
    }
    let catalog = arm_type_catalog();
    if let Some(rules) = catalog.get(&norm_arm) {
        let kind_low = kind.trim().to_ascii_lowercase();
        for rule in rules {
            if !rule.kind_tokens.is_empty()
                && rule
                    .kind_tokens
                    .iter()
                    .any(|tok| kind_low.contains(tok.as_str()))
            {
                return rule.neutral_id.clone();
            }
        }
        if let Some(default_rule) = rules.iter().find(|r| r.kind_tokens.is_empty()) {
            return default_rule.neutral_id.clone();
        }
        if let Some(first) = rules.first() {
            return first.neutral_id.clone();
        }
    }
    norm_arm
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedResource {
    pub neutral_id: String,
    pub neutral_type: String,
    pub scope_prefix: String,
    pub parent_id: Option<String>,
    pub provider_ref: String,
    pub envelope_json: Value,
    pub compare_fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedLink {
    pub from_id: String,
    pub from_type: String,
    pub link_type: String,
    pub to_id: String,
    pub to_type: String,
}

fn extract_resource_group_from_arm_id(arm_id: &str) -> String {
    let lower = arm_id.trim().to_ascii_lowercase();
    let marker = "/resourcegroups/";
    if let Some(idx) = lower.find(marker) {
        let rest = &lower[idx + marker.len()..];
        let end = rest.find('/').unwrap_or(rest.len());
        return String::from(&rest[..end]);
    }
    String::new()
}

fn extract_observed_state(props: &Value) -> Option<String> {
    let candidates = [
        props.pointer("/extended/instanceView/powerState/code"),
        props.pointer("/extended/instanceView/powerState/displayStatus"),
        props.pointer("/instanceView/powerState/code"),
        props.pointer("/powerState"),
        props.pointer("/runningStatus"),
        props.pointer("/runningState"),
        props.pointer("/operationalState"),
        props.pointer("/state"),
        props.pointer("/status"),
        props.pointer("/provisioningState"),
    ];
    for c in candidates {
        if let Some(s) = c.and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                return Some(String::from(s));
            }
        }
    }
    None
}

const MAX_HIDDEN_LINKS_PER_RESOURCE: usize = 8;
const MAX_HINT_STR_LEN: usize = 256;

fn sanitize_bounded_hint_str(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_HINT_STR_LEN)
        .collect()
}

/// Extract secret-free implicit telemetry linkage hints (hidden-link tags, App Insights
/// workspace link, Container Apps log workspace, AKS omsagent workspace, and LAW query posture).
/// Discovery != Authority: these are always stored under `unverified_telemetry_hints` and never
/// bypass the approved envelope or host allowlist.
fn extract_unverified_telemetry_hints(row: &Value, raw_props: &Value) -> Option<Value> {
    let mut hints = serde_json::Map::new();

    if let Some(tags) = row.get("tags").and_then(Value::as_object) {
        let mut hidden_links = Vec::new();
        for (k, v) in tags {
            if hidden_links.len() >= MAX_HIDDEN_LINKS_PER_RESOURCE {
                break;
            }
            if let Some(target) = k.strip_prefix("hidden-link:") {
                let target_clean = sanitize_bounded_hint_str(target);
                if !target_clean.is_empty() {
                    let rel = sanitize_bounded_hint_str(v.as_str().unwrap_or("Resource"));
                    hidden_links.push(json!({
                        "target_arm_id": target_clean,
                        "relation": if rel.is_empty() { String::from("Resource") } else { rel },
                    }));
                }
            }
        }
        if !hidden_links.is_empty() {
            hints.insert(String::from("hidden_links"), Value::Array(hidden_links));
        }
    }

    // Application Insights Workspace-based vs Classic mode hint
    if let Some(ws_rid) = raw_props
        .get("WorkspaceResourceId")
        .or_else(|| raw_props.get("workspaceResourceId"))
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("app_insights_mode"),
            Value::String(String::from("workspace_based")),
        );
        hints.insert(
            String::from("linked_workspace_arm_id"),
            Value::String(ws_rid),
        );
    } else if raw_props.get("InstrumentationKey").is_some()
        || raw_props.get("Application_Type").is_some()
    {
        hints.insert(
            String::from("app_insights_mode"),
            Value::String(String::from("classic")),
        );
    }

    // Container Apps Environment Log Analytics customerId
    if let Some(cid) = raw_props
        .get("appLogsConfiguration")
        .and_then(|c| c.get("logAnalyticsConfiguration"))
        .and_then(|l| l.get("customerId"))
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("container_app_log_workspace_id"),
            Value::String(cid),
        );
    }

    // AKS Container Insights omsagent workspace resource ID
    if let Some(aks_ws) = raw_props
        .get("addonProfiles")
        .and_then(|a| a.get("omsagent"))
        .and_then(|o| o.get("config"))
        .and_then(|c| c.get("logAnalyticsWorkspaceResourceID"))
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("aks_omsagent_workspace_arm_id"),
            Value::String(aks_ws),
        );
    }

    // Log Analytics Workspace query posture & access control mode
    if let Some(pub_q) = raw_props
        .get("publicNetworkAccessForQuery")
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("public_network_access_for_query"),
            Value::String(pub_q),
        );
    }
    if let Some(res_perm) = raw_props
        .get("features")
        .and_then(|f| f.get("enableLogAccessUsingOnlyResourcePermissions"))
        .and_then(Value::as_bool)
    {
        hints.insert(
            String::from("allow_resource_centric_query"),
            Value::Bool(res_perm),
        );
    }

    // AMPLS (Azure Monitor Private Link Scope) query access mode posture
    if let Some(ampls_mode) = raw_props
        .get("accessModeSettings")
        .and_then(|a| a.get("queryAccessMode"))
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("ampls_query_access_mode"),
            Value::String(ampls_mode),
        );
    }

    // Data Collection Rule (DCR) transformKql drop/filtering awareness & custom *_CL targets
    let dcr_analysis = fdai_domain_core::telemetry_governance::analyze_dcr_transform_kql(raw_props);
    if dcr_analysis.has_transform_kql || !dcr_analysis.custom_output_tables.is_empty() {
        hints.insert(
            String::from("dcr_has_transform_kql"),
            Value::Bool(dcr_analysis.has_transform_kql),
        );
        hints.insert(
            String::from("dcr_may_filter_logs"),
            Value::Bool(dcr_analysis.may_filter_logs),
        );
        if !dcr_analysis.custom_output_tables.is_empty() {
            hints.insert(
                String::from("dcr_custom_output_tables"),
                json!(dcr_analysis.custom_output_tables),
            );
        }
    }

    // Azure Monitor Workspace (Managed Prometheus) PromQL endpoint hint (unverified until enrolled)
    if let Some(prom_ep) = raw_props
        .get("metrics")
        .and_then(|m| m.get("prometheusQueryEndpoint"))
        .and_then(Value::as_str)
        .map(sanitize_bounded_hint_str)
        .filter(|s| !s.is_empty())
    {
        hints.insert(
            String::from("managed_prometheus_query_endpoint_hint"),
            Value::String(prom_ep),
        );
    }

    if hints.is_empty() {
        None
    } else {
        hints.insert(String::from("unverified_hint"), Value::Bool(true));
        Some(Value::Object(hints))
    }
}

fn truncate_inner_props(mut inner: serde_json::Map<String, Value>) -> Value {
    let full = Value::Object(inner.clone());
    if serde_json::to_vec(&full).map_or(usize::MAX, |b| b.len()) <= MAX_PROPS_BYTES {
        return full;
    }
    // Always evict non-authoritative hints first so security-critical ARM properties/tags survive.
    for key in ["unverified_telemetry_hints", "properties", "tags"] {
        inner.remove(key);
        let candidate = Value::Object(inner.clone());
        if serde_json::to_vec(&candidate).map_or(usize::MAX, |b| b.len()) <= MAX_PROPS_BYTES {
            let mut out = inner;
            out.insert(String::from("_truncated"), Value::Bool(true));
            return Value::Object(out);
        }
    }
    let name = inner
        .get("name")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    json!({ "_truncated": true, "resource_id_hint": name })
}

fn compute_resource_fingerprint(
    name: &str,
    neutral_type: &str,
    location: &str,
    rg_lower: &str,
    state: Option<&str>,
    tags: Option<&Value>,
    provisioning_state: Option<&str>,
) -> String {
    let payload = json!({
        "name": name,
        "type": neutral_type,
        "location": location,
        "rg": rg_lower,
        "state": state.unwrap_or(""),
        "provisioningState": provisioning_state.unwrap_or(""),
        "tags": tags.cloned().unwrap_or_else(|| json!({})),
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    sha256_hex(&bytes)
}

/// Project one raw Azure Resource Graph row (`ResourceContainers`, `Resources`, or `AuthorizationResources`)
/// into one or more CSP-neutral `ProjectedResource` records (including nested VNet subnets).
#[must_use]
pub fn project_arg_row(row: &Value) -> (Vec<ProjectedResource>, Vec<ProjectedLink>) {
    let raw_id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
    let raw_type = row.get("type").and_then(Value::as_str).unwrap_or("").trim();
    if raw_id.is_empty() || raw_type.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let name = row
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| raw_id.rsplit('/').next().unwrap_or(raw_id));
    let kind = row.get("kind").and_then(Value::as_str).unwrap_or("").trim();
    let location = row
        .get("location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let subscription_id = row
        .get("subscriptionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| extract_subscription_from_arm_id(raw_id));
    let scope_prefix = scope_prefix_for_subscription(&subscription_id);
    let neutral_id = to_neutral_id(raw_id);
    let neutral_type = resolve_neutral_resource_type(raw_type, kind);
    let parent_id = if neutral_type == "subscription" {
        None
    } else if let Some(p) = parent_neutral_id(raw_id) {
        Some(p)
    } else {
        Some(scope_prefix.clone())
    };

    let rg_lower = if neutral_type == "resource-group" {
        name.to_ascii_lowercase()
    } else {
        row.get("resourceGroup")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_resource_group_from_arm_id(raw_id))
    };

    let raw_props = row
        .get("properties")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let observed_state = extract_observed_state(&raw_props);
    let prov_state = raw_props
        .get("provisioningState")
        .and_then(Value::as_str)
        .map(str::trim);

    let canonical_provider_type = if neutral_type == "resource-group" {
        String::from("Microsoft.Resources/resourceGroups")
    } else {
        String::from(raw_type)
    };

    let mut inner = serde_json::Map::new();
    inner.insert(String::from("kind"), Value::String(String::from(kind)));
    inner.insert(String::from("name"), Value::String(String::from(name)));
    if !location.is_empty() {
        inner.insert(String::from("region"), Value::String(location.clone()));
        inner.insert(String::from("location"), Value::String(location.clone()));
    }
    if let Some(pid) = &parent_id {
        inner.insert(String::from("parent_id"), Value::String(pid.clone()));
    }
    inner.insert(String::from("properties"), raw_props.clone());
    inner.insert(
        String::from("providerType"),
        Value::String(canonical_provider_type),
    );
    if !raw_id.trim().is_empty() {
        inner.insert(
            String::from("providerRef"),
            Value::String(String::from(raw_id)),
        );
    }
    if !rg_lower.is_empty() {
        inner.insert(String::from("resourceGroup"), Value::String(rg_lower.clone()));
        inner.insert(String::from("resource_group"), Value::String(rg_lower.clone()));
    }
    if !subscription_id.is_empty() && subscription_id != "unknown" {
        inner.insert(
            String::from("subscriptionId"),
            Value::String(subscription_id.clone()),
        );
    }
    if let Some(tags) = row.get("tags").filter(|v| v.is_object()) {
        inner.insert(String::from("tags"), tags.clone());
    }
    if let Some(sku) = row.get("sku").filter(|v| !v.is_null()) {
        inner.insert(String::from("sku"), sku.clone());
    }
    if let Some(identity) = row.get("identity").filter(|v| v.is_object()) {
        if let Some(id_type) = identity.get("type").and_then(Value::as_str) {
            inner.insert(String::from("identity_type"), Value::String(String::from(id_type)));
        }
    }
    if let Some(st) = &observed_state {
        inner.insert(String::from("state"), Value::String(st.clone()));
        inner.insert(String::from("status"), Value::String(st.clone()));
    }
    if let Some(hints) = extract_unverified_telemetry_hints(row, &raw_props) {
        inner.insert(String::from("unverified_telemetry_hints"), hints);
    }

    let bounded_inner = truncate_inner_props(inner);
    let mut envelope = serde_json::Map::new();
    envelope.insert(String::from("id"), Value::String(neutral_id.clone()));
    envelope.insert(String::from("name"), Value::String(String::from(name)));
    envelope.insert(String::from("type"), Value::String(neutral_type.clone()));
    if !location.is_empty() {
        envelope.insert(String::from("location"), Value::String(location.clone()));
    }
    if let Some(pid) = &parent_id {
        envelope.insert(String::from("parent_id"), Value::String(pid.clone()));
    }
    envelope.insert(String::from("properties"), bounded_inner);

    let fp = compute_resource_fingerprint(
        name,
        &neutral_type,
        &location,
        &rg_lower,
        observed_state.as_deref(),
        row.get("tags").filter(|v| v.is_object()),
        prov_state,
    );

    let mut out_resources = vec![ProjectedResource {
        neutral_id: neutral_id.clone(),
        neutral_type: neutral_type.clone(),
        scope_prefix: scope_prefix.clone(),
        parent_id: parent_id.clone(),
        provider_ref: String::from(raw_id),
        envelope_json: Value::Object(envelope),
        compare_fingerprint: fp,
    }];
    let mut out_links = Vec::new();

    if let Some(pid) = &parent_id {
        let from_type = if neutral_type == "resource-group" || pid == &scope_prefix {
            String::from("subscription")
        } else {
            String::from("resource-group")
        };
        out_links.push(ProjectedLink {
            from_id: pid.clone(),
            from_type,
            link_type: String::from("contains"),
            to_id: neutral_id.clone(),
            to_type: neutral_type.clone(),
        });
    }

    // Materialize nested VNet subnets so existing `network.subnet` nodes stay in sync.
    if neutral_type == "network.vnet" {
        if let Some(subnets) = raw_props.get("subnets").and_then(Value::as_array) {
            for subnet in subnets {
                let s_id = subnet.get("id").and_then(Value::as_str).unwrap_or("").trim();
                let s_name = subnet
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| s_id.rsplit('/').next().unwrap_or(""));
                if s_id.is_empty() || s_name.is_empty() {
                    continue;
                }
                let s_neutral_id = to_neutral_id(s_id);
                let s_props = subnet
                    .get("properties")
                    .cloned()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                let s_prov = s_props
                    .get("provisioningState")
                    .and_then(Value::as_str)
                    .map(str::trim);
                let s_inner = json!({
                    "kind": "",
                    "name": s_name,
                    "region": location,
                    "location": location,
                    "parent_id": neutral_id,
                    "properties": s_props,
                    "providerType": "Microsoft.Network/virtualNetworks/subnets",
                    "resourceGroup": rg_lower,
                    "resource_group": rg_lower,
                    "subscriptionId": subscription_id,
                });
                let s_env = json!({
                    "id": s_neutral_id,
                    "name": s_name,
                    "type": "network.subnet",
                    "location": location,
                    "parent_id": neutral_id,
                    "properties": s_inner,
                });
                let s_fp = compute_resource_fingerprint(
                    s_name,
                    "network.subnet",
                    &location,
                    &rg_lower,
                    s_prov,
                    None,
                    s_prov,
                );
                out_resources.push(ProjectedResource {
                    neutral_id: s_neutral_id.clone(),
                    neutral_type: String::from("network.subnet"),
                    scope_prefix: scope_prefix.clone(),
                    parent_id: Some(neutral_id.clone()),
                    provider_ref: String::from(s_id),
                    envelope_json: s_env,
                    compare_fingerprint: s_fp,
                });
                out_links.push(ProjectedLink {
                    from_id: neutral_id.clone(),
                    from_type: String::from("network.vnet"),
                    link_type: String::from("contains"),
                    to_id: s_neutral_id,
                    to_type: String::from("network.subnet"),
                });
            }
        }
    }

    (out_resources, out_links)
}

#[derive(Clone, Debug, Default)]
struct TelemetrySeed {
    started_ms: i64,
    cycle_seq: u64,
    lanes: ObserverLanesSnapshot,
    recent_cycles: Vec<LaneCycleRecord>,
}

#[derive(Clone, Debug)]
struct SyncCycleReport {
    cycle_seq: u64,
    duration_ms: u64,
    subscriptions_observed: usize,
    observed_resources_count: usize,
    observed_resource_groups_count: usize,
    observed_role_assignments_count: usize,
    inserted_count: usize,
    updated_count: usize,
    deleted_count: usize,
    links_upserted_count: usize,
    journal_entries_written: usize,
    db_azure_resources_total: i64,
    db_resource_groups_total: i64,
    lanes: ObserverLanesSnapshot,
    recent_cycles: Vec<LaneCycleRecord>,
}

#[derive(Clone, Debug)]
struct ArgQueryPageResult {
    rows: Vec<Value>,
    complete: bool,
}

async fn send_arm_json(
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);

    let payload = match body {
        Some(v) => Bytes::from(serde_json::to_vec(&v).map_err(|e| e.to_string())?),
        None => Bytes::new(),
    };
    let req = Request::builder()
        .method(method)
        .uri(url)
        .header("Authorization", format!("Bearer {bearer_token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(Full::new(payload))
        .map_err(|e| format!("failed to build ARM request: {e}"))?;

    let resp = tokio::time::timeout(ARM_REQUEST_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("ARM request timed out"))?
        .map_err(|e| format!("ARM request failed: {e}"))?;

    let status = resp.status();
    let collected = tokio::time::timeout(
        ARM_REQUEST_TIMEOUT,
        Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES).collect(),
    )
    .await
    .map_err(|_| String::from("ARM response body timed out"))?
    .map_err(|e| format!("ARM response read error: {e}"))?;
    let bytes = collected.to_bytes();

    if !status.is_success() {
        let preview = String::from_utf8_lossy(&bytes);
        let snippet: String = preview.chars().take(240).collect();
        return Err(format!("ARM HTTP {status}: {snippet}"));
    }

    serde_json::from_slice(&bytes).map_err(|e| format!("ARM JSON decode error: {e}"))
}

async fn discover_enabled_subscriptions(
    arm_base: &str,
    token: &str,
) -> Result<Vec<String>, String> {
    let url = format!("{arm_base}/subscriptions?api-version=2022-12-01");
    let json = send_arm_json(Method::GET, &url, token, None).await?;
    let mut subs = Vec::new();
    if let Some(items) = json.get("value").and_then(Value::as_array) {
        for item in items {
            let state = item.get("state").and_then(Value::as_str).unwrap_or("");
            let sub_id = item
                .get("subscriptionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if state.eq_ignore_ascii_case("Enabled") && !sub_id.is_empty() {
                subs.push(String::from(sub_id));
            }
        }
    }
    Ok(subs)
}

async fn query_arg_paginated(
    arm_base: &str,
    token: &str,
    subscriptions: &[String],
    kql: &str,
) -> Result<ArgQueryPageResult, String> {
    let url = format!("{arm_base}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let mut all_rows = Vec::new();
    let mut skip_token: Option<String> = None;
    let mut complete = false;

    for _ in 0..ARG_MAX_PAGES {
        let mut options = json!({
            "resultFormat": "objectArray",
            "$top": ARG_PAGE_SIZE,
        });
        if let Some(st) = &skip_token {
            if let Some(obj) = options.as_object_mut() {
                obj.insert(String::from("$skipToken"), Value::String(st.clone()));
            }
        }
        let body = json!({
            "subscriptions": subscriptions,
            "query": kql,
            "options": options,
        });
        let resp = send_arm_json(Method::POST, &url, token, Some(body)).await?;
        if let Some(arr) = resp.get("data").and_then(Value::as_array) {
            all_rows.extend(arr.iter().cloned());
        }
        let next_skip = resp
            .get("$skipToken")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if next_skip.is_none() {
            complete = true;
            break;
        }
        skip_token = next_skip;
    }

    Ok(ArgQueryPageResult {
        rows: all_rows,
        complete,
    })
}

#[derive(Clone, Debug)]
struct ExistingRowMeta {
    neutral_type: String,
    fingerprint: String,
    updated_recently: bool,
}

fn validate_arm_next_link(
    next_link: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = next_link.trim();
    if trimmed.starts_with("https://management.azure.com/") {
        return Ok(String::from(trimmed));
    }
    if allow_loopback_test
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://[::1]:"))
    {
        return Ok(String::from(trimmed));
    }
    Err("ARM nextLink rejected: origin is outside https://management.azure.com")
}

async fn list_arm_paginated(
    initial_url: &str,
    token: &str,
    allow_loopback_test: bool,
) -> Result<ArgQueryPageResult, String> {
    let mut url = String::from(initial_url);
    let mut all_rows = Vec::new();
    let mut complete = false;

    for _ in 0..ARM_LIST_MAX_PAGES {
        let resp = send_arm_json(Method::GET, &url, token, None).await?;
        if let Some(arr) = resp.get("value").and_then(Value::as_array) {
            all_rows.extend(arr.iter().cloned());
        }
        let next = resp
            .get("nextLink")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match next {
            None => {
                complete = true;
                break;
            }
            Some(next_url) => {
                url = validate_arm_next_link(next_url, allow_loopback_test)?;
            }
        }
    }

    Ok(ArgQueryPageResult {
        rows: all_rows,
        complete,
    })
}

fn existing_row_fingerprint(row_props: &Value) -> String {
    let name = row_props.get("name").and_then(Value::as_str).unwrap_or("");
    let ntype = row_props.get("type").and_then(Value::as_str).unwrap_or("");
    let location = row_props
        .get("location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let inner = row_props.get("properties").unwrap_or(&Value::Null);
    let rg_lower = inner
        .get("resource_group")
        .or_else(|| inner.get("resourceGroup"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let state = inner
        .get("state")
        .or_else(|| inner.get("status"))
        .and_then(Value::as_str)
        .or_else(|| {
            inner
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
        });
    let prov = inner
        .pointer("/properties/provisioningState")
        .and_then(Value::as_str);
    let tags = inner.get("tags").filter(|v| v.is_object());
    compute_resource_fingerprint(name, ntype, &location, &rg_lower, state, tags, prov)
}

#[derive(Clone, Copy, Debug)]
struct CompletenessFlags {
    resource_groups: bool,
    subscriptions: bool,
    resources: bool,
    subnets: bool,
    role_assignments: bool,
    /// When true (ARM fast lane), never overwrite existing non-RG rows whose detailed
    /// properties came from ARG; still insert new rows, update RGs, and tombstone deletions.
    preserve_existing_resource_properties: bool,
    /// When true (ARG deep lane), skip tombstoning rows updated within the last 5 minutes
    /// so eventual ARG indexing lag never flickers rows just inserted by ARM fast lane.
    skip_recent_tombstones: bool,
}

impl AzureInventoryObserverState {
    async fn execute_arm_fast_cycle(
        &self,
        token: &str,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, String> {
        let arm_base =
            validate_arm_base_url(&self.config.arm_base_url, self.config.allow_loopback_test)?;
        let subscriptions = self.resolve_subscriptions(&arm_base, token).await?;
        if subscriptions.is_empty() {
            return Err(String::from(
                "no enabled Azure subscriptions discovered for current identity",
            ));
        }

        let mut all_rows: Vec<Value> = Vec::new();
        let mut rgs_complete = true;
        let mut res_complete = true;

        for sub_id in &subscriptions {
            let rg_url = format!(
                "{arm_base}/subscriptions/{sub_id}/resourcegroups?api-version=2021-04-01"
            );
            let rg_res =
                list_arm_paginated(&rg_url, token, self.config.allow_loopback_test).await?;
            rgs_complete &= rg_res.complete;
            all_rows.extend(rg_res.rows);

            let res_url =
                format!("{arm_base}/subscriptions/{sub_id}/resources?api-version=2021-04-01");
            match list_arm_paginated(&res_url, token, self.config.allow_loopback_test).await {
                Ok(r) => {
                    res_complete &= r.complete;
                    all_rows.extend(r.rows);
                }
                Err(_) => {
                    res_complete = false;
                }
            }
        }

        persist_observed_rows(
            &self.config,
            SyncLane::ArmFast,
            &subscriptions,
            &all_rows,
            CompletenessFlags {
                resource_groups: rgs_complete,
                subscriptions: false,
                resources: res_complete,
                subnets: false,
                role_assignments: false,
                preserve_existing_resource_properties: true,
                skip_recent_tombstones: false,
            },
            seed,
        )
        .await
    }

    async fn execute_arg_deep_cycle(
        &self,
        token: &str,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, String> {
        let arm_base =
            validate_arm_base_url(&self.config.arm_base_url, self.config.allow_loopback_test)?;
        let subscriptions = self.resolve_subscriptions(&arm_base, token).await?;
        if subscriptions.is_empty() {
            return Err(String::from(
                "no enabled Azure subscriptions discovered for current identity",
            ));
        }

        let containers =
            query_arg_paginated(&arm_base, token, &subscriptions, RESOURCE_CONTAINERS_KQL).await?;
        let resources =
            query_arg_paginated(&arm_base, token, &subscriptions, RESOURCES_KQL).await?;
        let role_assignments = match query_arg_paginated(
            &arm_base,
            token,
            &subscriptions,
            AUTHORIZATION_RESOURCES_KQL,
        )
        .await
        {
            Ok(res) => res,
            Err(_) => ArgQueryPageResult {
                rows: Vec::new(),
                complete: false,
            },
        };

        let mut all_rows =
            Vec::with_capacity(containers.rows.len() + resources.rows.len() + role_assignments.rows.len());
        all_rows.extend(containers.rows);
        all_rows.extend(resources.rows);
        all_rows.extend(role_assignments.rows);

        persist_observed_rows(
            &self.config,
            SyncLane::ArgDeep,
            &subscriptions,
            &all_rows,
            CompletenessFlags {
                resource_groups: containers.complete,
                subscriptions: containers.complete,
                resources: resources.complete,
                subnets: resources.complete,
                role_assignments: role_assignments.complete,
                preserve_existing_resource_properties: false,
                skip_recent_tombstones: true,
            },
            seed,
        )
        .await
    }
}

async fn persist_observed_rows(
    config: &ObserverConfig,
    lane: SyncLane,
    subscriptions: &[String],
    rows: &[Value],
    flags: CompletenessFlags,
    seed: &TelemetrySeed,
) -> Result<SyncCycleReport, String> {
    let dsn = config
        .database_url
        .as_deref()
        .ok_or_else(|| String::from("FDAI_DATABASE_URL is not configured"))?;
    let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;

    let mut projected_by_id: BTreeMap<String, ProjectedResource> = BTreeMap::new();
    let mut links_set: BTreeMap<(String, String, String), ProjectedLink> = BTreeMap::new();
    let mut rg_count = 0_usize;
    let mut role_count = 0_usize;

    for row in rows {
        let (recs, links) = project_arg_row(row);
        for rec in recs {
            if rec.neutral_type == "resource-group" {
                rg_count += 1;
            } else if rec.neutral_type == "authorization.role-assignment" {
                role_count += 1;
            }
            projected_by_id.insert(rec.neutral_id.clone(), rec);
        }
        for link in links {
            links_set.insert(
                (link.from_id.clone(), link.link_type.clone(), link.to_id.clone()),
                link,
            );
        }
    }

    let observed_scopes: BTreeSet<String> = subscriptions
        .iter()
        .map(|s| scope_prefix_for_subscription(s))
        .collect();

    let mut client = PgWireClient::connect(&pg_cfg).await?;

    // Resolve existing catalog metadata dynamically so constraints stay 100% consistent.
    let res_meta = client
        .simple_query(
            "SELECT type_version, catalog_digest FROM ontology_resource \
             WHERE object_type = 'Resource' AND type_version IS NOT NULL AND catalog_digest IS NOT NULL \
             LIMIT 1",
        )
        .await?;
    let (res_type_ver, res_cat_digest) = res_meta
        .rows
        .first()
        .and_then(|r| Some((r.first()?.clone()?, r.get(1)?.clone()?)))
        .map_or((None, None), |(v, d)| (Some(v), Some(d)));

    let link_meta = client
        .simple_query(
            "SELECT type_version, catalog_digest FROM ontology_link \
             WHERE link_type = 'contains' AND type_version IS NOT NULL AND catalog_digest IS NOT NULL \
             LIMIT 1",
        )
        .await?;
    let (link_type_ver, link_cat_digest) = link_meta
        .rows
        .first()
        .and_then(|r| Some((r.first()?.clone()?, r.get(1)?.clone()?)))
        .map_or((None, None), |(v, d)| (Some(v), Some(d)));

    // Load existing Resource rows for observed subscription scopes.
    let mut existing: HashMap<String, ExistingRowMeta> = HashMap::new();
    for scope in &observed_scopes {
        let eq_lit = pg_quote_literal(scope);
        let like_lit = pg_quote_literal(&format!("{scope}/%"));
        let sql = format!(
            "SELECT id, properties::text, (updated_at > NOW() - INTERVAL '5 minutes') AS is_recent \
             FROM ontology_resource \
             WHERE object_type = 'Resource' AND (id = {eq_lit} OR id LIKE {like_lit})"
        );
        let res = client.simple_query(&sql).await?;
        for row in res.rows {
            if let (Some(Some(id)), Some(Some(props_raw))) = (row.first(), row.get(1)) {
                let is_recent = row
                    .get(2)
                    .and_then(|v| v.as_deref())
                    .is_some_and(|s| matches!(s.trim(), "t" | "true" | "TRUE" | "1"));
                if let Ok(props_val) = serde_json::from_str::<Value>(props_raw) {
                    let ntype = props_val
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let fp = existing_row_fingerprint(&props_val);
                    existing.insert(
                        id.clone(),
                        ExistingRowMeta {
                            neutral_type: ntype,
                            fingerprint: fp,
                            updated_recently: is_recent,
                        },
                    );
                }
            }
        }
    }

    let mut to_insert: Vec<&ProjectedResource> = Vec::new();
    let mut to_update: Vec<&ProjectedResource> = Vec::new();
    for rec in projected_by_id.values() {
        match existing.get(&rec.neutral_id) {
            None => to_insert.push(rec),
            Some(prev) => {
                if flags.preserve_existing_resource_properties
                    && rec.neutral_type != "resource-group"
                {
                    continue;
                }
                if prev.fingerprint != rec.compare_fingerprint {
                    to_update.push(rec);
                }
            }
        }
    }

    // Strictly bounded tombstone detection: only delete rows whose authoritative lane succeeded completely.
    let mut to_delete: Vec<(String, String, String)> = Vec::new();
    for (existing_id, meta) in &existing {
        if projected_by_id.contains_key(existing_id) {
            continue;
        }
        if flags.skip_recent_tombstones && meta.updated_recently {
            continue;
        }
        let ntype = meta.neutral_type.as_str();
        let eligible = if ntype == "resource-group" {
            flags.resource_groups
        } else if ntype == "subscription" {
            flags.subscriptions
        } else if ntype == "authorization.role-assignment" {
            flags.role_assignments
        } else if ntype == "network.subnet" {
            flags.subnets
        } else if NON_TOP_LEVEL_RESOURCE_TYPES.contains(&ntype) {
            false
        } else {
            flags.resources
        };
        if eligible {
            let scope_ref = existing_id
                .split('/')
                .next()
                .unwrap_or("")
                .to_string();
            to_delete.push((existing_id.clone(), meta.neutral_type.clone(), scope_ref));
        }
    }

    let now_iso = format_utc_rfc3339_now();
    let run_rev = format!("azure-{}:{}", lane.as_str(), current_unix_ms());
    let mut journal_entries_written = 0_usize;
    let mut links_upserted_count = 0_usize;

    // Ensure official migration 0070 writer-protocol barrier exists if absent, never overwriting existing value.
    client
        .simple_query(
            "INSERT INTO state_kv (key, value) VALUES \
             ('ontology:writer-protocol', jsonb_build_object('schema_version', '1.0.0', 'minimum_writer_version', 1)) \
             ON CONFLICT (key) DO NOTHING",
        )
        .await?;

    let has_bitemp_table = client
        .simple_query("SELECT to_regclass('ontology_topology_bitemporal') IS NOT NULL")
        .await
        .ok()
        .and_then(|res| {
            res.rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
                .map(|s| s == "t")
        })
        .unwrap_or(false);

    let mut pending_journal_sqls: Vec<String> = Vec::new();

    if !to_insert.is_empty() || !to_update.is_empty() || !to_delete.is_empty() {
        client.simple_query("BEGIN").await?;
        let tx_res: Result<(), String> = async {
            client
                .simple_query("SELECT set_config('fdai.ontology_writer_protocol', '2', true)")
                .await?;

            let tv_sql = res_type_ver
                .as_deref()
                .map(pg_quote_literal)
                .unwrap_or_else(|| String::from("NULL"));
            let cd_sql = res_cat_digest
                .as_deref()
                .map(pg_quote_literal)
                .unwrap_or_else(|| String::from("NULL"));

            for rec in to_insert.iter().chain(to_update.iter()) {
                let id_lit = pg_quote_literal(&rec.neutral_id);
                let props_str = serde_json::to_string(&rec.envelope_json)
                    .map_err(|e| format!("json encode failed: {e}"))?;
                let props_lit = pg_quote_literal(&props_str);
                let upsert_sql = format!(
                    "INSERT INTO ontology_resource (id, object_type, properties, revision, type_version, catalog_digest) \
                     VALUES ({id_lit}, 'Resource', {props_lit}::jsonb, 1, {tv_sql}, {cd_sql}) \
                     ON CONFLICT (id) DO UPDATE SET \
                       properties = EXCLUDED.properties, \
                       updated_at = NOW(), \
                       revision = ontology_resource.revision + 1 \
                     WHERE ontology_resource.properties IS DISTINCT FROM EXCLUDED.properties"
                );
                client.simple_query(&upsert_sql).await?;

                pending_journal_sqls.push(build_journal_upsert_sql(
                    rec,
                    &props_str,
                    &now_iso,
                    &run_rev,
                ));
            }

            if let (Some(ltv), Some(lcd)) = (link_type_ver.as_deref(), link_cat_digest.as_deref()) {
                let ltv_lit = pg_quote_literal(ltv);
                let lcd_lit = pg_quote_literal(lcd);
                let changed_ids: BTreeSet<&str> = to_insert
                    .iter()
                    .chain(to_update.iter())
                    .map(|r| r.neutral_id.as_str())
                    .collect();
                for link in links_set.values() {
                    if !changed_ids.contains(link.to_id.as_str())
                        && !changed_ids.contains(link.from_id.as_str())
                    {
                        continue;
                    }
                    if !projected_by_id.contains_key(&link.from_id)
                        && !existing.contains_key(&link.from_id)
                    {
                        continue;
                    }
                    let from_lit = pg_quote_literal(&link.from_id);
                    let to_lit = pg_quote_literal(&link.to_id);
                    let lt_lit = pg_quote_literal(&link.link_type);
                    let link_sql = format!(
                        "INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
                         VALUES ({lt_lit}, {from_lit}, {to_lit}, '{{}}'::jsonb, {ltv_lit}, {lcd_lit}) \
                         ON CONFLICT (from_id, link_type, to_id) DO NOTHING"
                    );
                    client.simple_query(&link_sql).await?;
                    links_upserted_count += 1;

                    if has_bitemp_table {
                        let sub_scope = link
                            .from_id
                            .split('/')
                            .next()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("default");
                        if let Ok(bitemp_sql) = build_insert_bitemporal_topology_edge_sql(
                            &BitemporalTopologyEdgeRecord {
                                subscription_id: sub_scope.to_string(),
                                source_ref: link.from_id.clone(),
                                relation_type: link.link_type.clone(),
                                target_ref: link.to_id.clone(),
                                weight: 1.0,
                                unless_inhibitors_json: String::from("[]"),
                                graph_generation: 1,
                                valid_from_iso: now_iso.clone(),
                            },
                        ) {
                            client.simple_query("SAVEPOINT bitemp_edge").await?;
                            if client.simple_query(&bitemp_sql).await.is_err() {
                                client.simple_query("ROLLBACK TO SAVEPOINT bitemp_edge").await?;
                            }
                            client.simple_query("RELEASE SAVEPOINT bitemp_edge").await?;
                        }
                    }
                }
            }

            for (del_id, del_type, del_scope) in &to_delete {
                let id_lit = pg_quote_literal(del_id);
                // Clean up dependent ontology_finding rows before deleting the retired
                // ontology_resource so ontology_finding_resource_ref_fkey does not abort
                // the observer sync transaction. Isolate per-resource delete with a SAVEPOINT.
                client.simple_query("SAVEPOINT del_res").await?;
                let del_findings_sql = format!(
                    "DELETE FROM ontology_finding WHERE resource_ref = {id_lit}"
                );
                let del_sql = format!(
                    "DELETE FROM ontology_resource WHERE id = {id_lit} AND object_type = 'Resource'"
                );
                let del_ok = match client.simple_query(&del_findings_sql).await {
                    Ok(_) => client.simple_query(&del_sql).await.is_ok(),
                    Err(_) => false,
                };
                if !del_ok {
                    client
                        .simple_query("ROLLBACK TO SAVEPOINT del_res")
                        .await?;
                    client.simple_query("RELEASE SAVEPOINT del_res").await?;
                    eprintln!(
                        "[azure-inventory-observer] skipped delete for still-referenced resource {del_id}"
                    );
                    continue;
                }
                client.simple_query("RELEASE SAVEPOINT del_res").await?;
                if has_bitemp_table {
                    if let Ok(close_sql) =
                        build_close_bitemporal_topology_edges_sql(del_scope, del_id, &now_iso)
                    {
                        client.simple_query("SAVEPOINT bitemp_edge").await?;
                        if client.simple_query(&close_sql).await.is_err() {
                            client.simple_query("ROLLBACK TO SAVEPOINT bitemp_edge").await?;
                        }
                        client.simple_query("RELEASE SAVEPOINT bitemp_edge").await?;
                    }
                }
                pending_journal_sqls.push(build_journal_delete_sql(
                    del_id,
                    del_type,
                    del_scope,
                    &now_iso,
                    &run_rev,
                ));
            }

            for jsql in &pending_journal_sqls {
                client.simple_query(jsql).await?;
                journal_entries_written += 1;
            }
            Ok(())
        }
        .await;

        match tx_res {
            Ok(()) => {
                client.simple_query("COMMIT").await?;
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK").await;
                let _ = client.terminate().await;
                return Err(err);
            }
        }
    }

    // Measure authoritative post-sync totals from PostgreSQL.
    let counts = client
        .simple_query(
            "SELECT count(*), \
             count(*) FILTER (WHERE properties->>'type' = 'resource-group') \
             FROM ontology_resource WHERE object_type = 'Resource'",
        )
        .await?;
    let crow = counts.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let db_azure_resources_total = crow
        .first()
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let db_resource_groups_total = crow
        .get(1)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let kv_key_lit = pg_quote_literal(OBSERVER_STATUS_KV_KEY);

    // Seed monotonic cycle_seq / per-lane records / bounded ring buffer from existing state_kv on first boot.
    let (mut base_seq, mut lanes, mut recent_cycles) =
        (seed.cycle_seq, seed.lanes.clone(), seed.recent_cycles.clone());
    if base_seq == 0 {
        if let Ok(prev_kv) = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {kv_key_lit} LIMIT 1"
            ))
            .await
        {
            if let Some(raw_prev) = prev_kv
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
            {
                if let Ok(prev_val) = serde_json::from_str::<Value>(raw_prev) {
                    base_seq = prev_val
                        .get("cycle_seq")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if let Some(l_val) = prev_val.get("lanes") {
                        if let Ok(parsed_lanes) =
                            serde_json::from_value::<ObserverLanesSnapshot>(l_val.clone())
                        {
                            lanes = parsed_lanes;
                        }
                    }
                    if let Some(rc_val) = prev_val.get("recent_cycles") {
                        if let Ok(parsed_rc) =
                            serde_json::from_value::<Vec<LaneCycleRecord>>(rc_val.clone())
                        {
                            recent_cycles = parsed_rc;
                        }
                    }
                }
            }
        }
    }

    let next_seq = base_seq.saturating_add(1);
    let completed_epoch_ms = current_unix_ms();
    let duration_ms = if seed.started_ms > 0 && completed_epoch_ms >= seed.started_ms {
        u64::try_from(completed_epoch_ms - seed.started_ms).unwrap_or(0)
    } else {
        0
    };
    let delta_total = to_insert.len() + to_update.len() + to_delete.len();
    let cycle_record = LaneCycleRecord {
        seq: next_seq,
        lane: String::from(lane.as_str()),
        completed_at: now_iso.clone(),
        completed_epoch_ms,
        duration_ms,
        subscriptions_observed: subscriptions.len(),
        observed_resources_count: projected_by_id.len(),
        observed_resource_groups_count: rg_count,
        inserted_count: to_insert.len(),
        updated_count: to_update.len(),
        deleted_count: to_delete.len(),
        delta_total,
        db_azure_resources_total: Some(db_azure_resources_total),
        status: String::from("ok"),
    };
    match lane {
        SyncLane::ArmFast => lanes.arm_fast = Some(cycle_record.clone()),
        SyncLane::ArgDeep => lanes.arg_deep = Some(cycle_record.clone()),
    }
    recent_cycles.insert(0, cycle_record);
    recent_cycles.truncate(MAX_RECENT_CYCLES);

    let status_val = json!({
        "source": OBSERVER_SOURCE_IDENTITY,
        "lane": lane.as_str(),
        "cycle_seq": next_seq,
        "duration_ms": duration_ms,
        "fast_interval_secs": config.fast_interval_secs,
        "interval_secs": config.interval_secs,
        "synced_at": now_iso,
        "synced_epoch_ms": completed_epoch_ms,
        "subscriptions_observed": subscriptions.len(),
        "observed_resources_count": projected_by_id.len(),
        "observed_resource_groups_count": rg_count,
        "observed_role_assignments_count": role_count,
        "inserted_count": to_insert.len(),
        "updated_count": to_update.len(),
        "deleted_count": to_delete.len(),
        "delta_total": delta_total,
        "links_upserted_count": links_upserted_count,
        "journal_entries_written": journal_entries_written,
        "db_azure_resources_total": db_azure_resources_total,
        "db_resource_groups_total": db_resource_groups_total,
        "resource_groups_complete": flags.resource_groups,
        "resources_complete": flags.resources,
        "role_assignments_complete": flags.role_assignments,
        "lanes": lanes,
        "recent_cycles": recent_cycles,
    });
    let status_lit = pg_quote_literal(&status_val.to_string());
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({kv_key_lit}, {status_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await;

    let inv_campaign_val = json!({
        "source_id": "inventory",
        "domain": "inventory",
        "status": "healthy",
        "coverage": "ready",
        "freshness": "fresh",
        "owner_agent": "Huginn",
        "lane": lane.as_str(),
        "cycle_seq": next_seq,
        "duration_ms": duration_ms,
        "observed_resources_count": projected_by_id.len(),
        "inserted_count": to_insert.len(),
        "updated_count": to_update.len(),
        "deleted_count": to_delete.len(),
        "reason_codes": [],
        "observed_at": now_iso,
    });
    let inv_campaign_lit = pg_quote_literal(&inv_campaign_val.to_string());
    let inv_campaign_key_lit = pg_quote_literal("observation-campaign:source:inventory");
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({inv_campaign_key_lit}, {inv_campaign_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await;

    let _ = client.terminate().await;

    Ok(SyncCycleReport {
        cycle_seq: next_seq,
        duration_ms,
        subscriptions_observed: subscriptions.len(),
        observed_resources_count: projected_by_id.len(),
        observed_resource_groups_count: rg_count,
        observed_role_assignments_count: role_count,
        inserted_count: to_insert.len(),
        updated_count: to_update.len(),
        deleted_count: to_delete.len(),
        links_upserted_count,
        journal_entries_written,
        db_azure_resources_total,
        db_resource_groups_total,
        lanes,
        recent_cycles,
    })
}

fn build_journal_upsert_sql(
    rec: &ProjectedResource,
    props_str: &str,
    now_iso: &str,
    run_rev: &str,
) -> String {
    let content_digest = format!("sha256:{}", sha256_hex(props_str.as_bytes()));
    let idem_raw = format!("azure-observer:{run_rev}:upsert:{}", rec.neutral_id);
    let idem_key: String = idem_raw.chars().take(500).collect();
    let obs_seed = format!("{idem_key}|{content_digest}|{now_iso}");
    let observation_id = format!("sha256:{}", sha256_hex(obs_seed.as_bytes()));
    let src_event_id: String = format!("{run_rev}:{}", rec.neutral_id)
        .chars()
        .take(500)
        .collect();
    let provider_ref: String = rec.provider_ref.chars().take(500).collect();
    let subject_ref: String = rec.neutral_id.chars().take(500).collect();
    let subject_type: String = rec.neutral_type.chars().take(500).collect();

    format!(
        "INSERT INTO inventory_observation_journal (\
         observation_id, content_digest, schema_version, idempotency_key, \
         subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
         properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
         provider_ref, scope_ref, operation, operation_status, \
         source_identity, source_event_id, source_revision, \
         effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at\
         ) VALUES (\
         {}, {}, '1.0.0', {}, \
         'object', 'full', 'upsert', {}, {}, \
         {}::jsonb, ARRAY[]::text[], true, false, false, \
         {}, {}, 'azure.resource_graph.observe', 'Succeeded', \
         {}, {}, {}, \
         {}::timestamptz, {}::timestamptz, {}::timestamptz, NOW(), 'shadow', NOW()\
         ) ON CONFLICT DO NOTHING",
        pg_quote_literal(&observation_id),
        pg_quote_literal(&content_digest),
        pg_quote_literal(&idem_key),
        pg_quote_literal(&subject_ref),
        pg_quote_literal(&subject_type),
        pg_quote_literal(props_str),
        pg_quote_literal(&provider_ref),
        pg_quote_literal(&rec.scope_prefix),
        pg_quote_literal(OBSERVER_SOURCE_IDENTITY),
        pg_quote_literal(&src_event_id),
        pg_quote_literal(run_rev),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
    )
}

fn build_journal_delete_sql(
    del_id: &str,
    del_type: &str,
    scope_prefix: &str,
    now_iso: &str,
    run_rev: &str,
) -> String {
    let content_digest = format!("sha256:{}", sha256_hex(b"{}"));
    let idem_raw = format!("azure-observer:{run_rev}:delete:{del_id}");
    let idem_key: String = idem_raw.chars().take(500).collect();
    let obs_seed = format!("{idem_key}|{content_digest}|{now_iso}");
    let observation_id = format!("sha256:{}", sha256_hex(obs_seed.as_bytes()));
    let src_event_id: String = format!("{run_rev}:delete:{del_id}")
        .chars()
        .take(500)
        .collect();
    let subject_ref: String = del_id.chars().take(500).collect();
    let subject_type: String = if del_type.is_empty() {
        String::from("unknown")
    } else {
        del_type.chars().take(500).collect()
    };

    format!(
        "INSERT INTO inventory_observation_journal (\
         observation_id, content_digest, schema_version, idempotency_key, \
         subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
         properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
         provider_ref, scope_ref, operation, operation_status, \
         source_identity, source_event_id, source_revision, \
         effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at\
         ) VALUES (\
         {}, {}, '1.0.0', {}, \
         'object', 'tombstone', 'delete', {}, {}, \
         '{{}}'::jsonb, ARRAY[]::text[], false, false, true, \
         NULL, {}, 'azure.resource_graph.tombstone', 'Deleted', \
         {}, {}, {}, \
         {}::timestamptz, {}::timestamptz, {}::timestamptz, NOW(), 'shadow', NOW()\
         ) ON CONFLICT DO NOTHING",
        pg_quote_literal(&observation_id),
        pg_quote_literal(&content_digest),
        pg_quote_literal(&idem_key),
        pg_quote_literal(&subject_ref),
        pg_quote_literal(&subject_type),
        pg_quote_literal(scope_prefix),
        pg_quote_literal(OBSERVER_SOURCE_IDENTITY),
        pg_quote_literal(&src_event_id),
        pg_quote_literal(run_rev),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
    )
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_url_allowlist_blocks_non_arm_endpoints() {
        assert_eq!(
            validate_arm_base_url("https://management.azure.com/", false),
            Ok(String::from("https://management.azure.com"))
        );
        assert!(validate_arm_base_url("https://evil.example.com", false).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", false).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", true).is_ok());

        assert!(validate_arm_next_link(
            "https://management.azure.com/subscriptions/abc/resourcegroups?api-version=2021-04-01&$skiptoken=xyz",
            false
        ).is_ok());
        assert!(validate_arm_next_link("https://evil.example.com/next", false).is_err());
        assert!(validate_arm_next_link("http://127.0.0.1:18080/next", false).is_err());
        assert!(validate_arm_next_link("http://127.0.0.1:18080/next", true).is_ok());
    }

    #[test]
    fn neutral_id_and_parent_match_canonical_projection_contract() {
        let sub = "00000000-1111-2222-3333-444444444444";
        let scope = scope_prefix_for_subscription(sub);
        assert!(scope.starts_with("scope-"));
        assert_eq!(scope.len(), "scope-".len() + 16);

        let rg_arm = format!("/subscriptions/{sub}/resourceGroups/My-Sample-RG");
        assert_eq!(to_neutral_id(&rg_arm), format!("{scope}/resource-group/my-sample-rg"));
        assert_eq!(parent_neutral_id(&rg_arm), Some(scope.clone()));

        let vm_arm = format!(
            "/subscriptions/{sub}/resourceGroups/My-Sample-RG/providers/Microsoft.Compute/virtualMachines/vm-01"
        );
        assert_eq!(
            to_neutral_id(&vm_arm),
            format!("{scope}/resource-group/my-sample-rg/providers/microsoft.compute/virtualmachines/vm-01")
        );
        assert_eq!(
            parent_neutral_id(&vm_arm),
            Some(format!("{scope}/resource-group/my-sample-rg"))
        );

        let sub_arm = format!("/subscriptions/{sub}");
        assert_eq!(to_neutral_id(&sub_arm), scope);
        assert_eq!(parent_neutral_id(&sub_arm), None);
    }

    #[test]
    fn resource_type_catalog_maps_official_arm_types_and_kinds() {
        assert_eq!(
            resolve_neutral_resource_type("microsoft.resources/subscriptions/resourcegroups", ""),
            "resource-group"
        );
        assert_eq!(
            resolve_neutral_resource_type("Microsoft.Resources/subscriptions", ""),
            "subscription"
        );
        assert_eq!(
            resolve_neutral_resource_type("Microsoft.Compute/virtualMachines", ""),
            "compute.vm"
        );
        assert_eq!(
            resolve_neutral_resource_type("Microsoft.Network/virtualNetworks", ""),
            "network.vnet"
        );
        assert_eq!(
            resolve_neutral_resource_type("Microsoft.Web/sites", "functionapp,linux"),
            "compute.function"
        );
        assert_eq!(
            resolve_neutral_resource_type("Microsoft.Web/sites", "app,linux"),
            "compute.web-app"
        );
    }

    #[test]
    fn project_arg_row_emits_resource_group_and_nested_vnet_subnets() {
        let sub = "00000000-1111-2222-3333-444444444444";
        let rg_row = json!({
            "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
            "name": "rg-demo",
            "type": "microsoft.resources/subscriptions/resourcegroups",
            "location": "koreacentral",
            "subscriptionId": sub,
            "properties": { "provisioningState": "Succeeded" },
            "tags": { "env": "dev" }
        });
        let (rg_recs, rg_links) = project_arg_row(&rg_row);
        assert_eq!(rg_recs.len(), 1);
        assert_eq!(rg_recs[0].neutral_type, "resource-group");
        assert_eq!(rg_recs[0].envelope_json["type"], "resource-group");
        assert_eq!(
            rg_recs[0].envelope_json["properties"]["providerType"],
            "Microsoft.Resources/resourceGroups"
        );
        assert_eq!(rg_links.len(), 1);
        assert_eq!(rg_links[0].link_type, "contains");
        assert_eq!(rg_links[0].from_type, "subscription");

        let vnet_row = json!({
            "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main"),
            "name": "vnet-main",
            "type": "microsoft.network/virtualnetworks",
            "location": "koreacentral",
            "subscriptionId": sub,
            "resourceGroup": "rg-demo",
            "properties": {
                "provisioningState": "Succeeded",
                "subnets": [
                    {
                        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main/subnets/snet-app"),
                        "name": "snet-app",
                        "properties": { "provisioningState": "Succeeded" }
                    }
                ]
            }
        });
        let (vnet_recs, vnet_links) = project_arg_row(&vnet_row);
        assert_eq!(vnet_recs.len(), 2);
        assert_eq!(vnet_recs[0].neutral_type, "network.vnet");
        assert_eq!(vnet_recs[1].neutral_type, "network.subnet");
        assert_eq!(vnet_links.len(), 2);
        assert_eq!(vnet_links[1].from_type, "network.vnet");
        assert_eq!(vnet_links[1].to_type, "network.subnet");
    }

    #[test]
    fn fingerprint_stays_stable_when_unchanged_and_changes_on_tag_or_location_edit() {
        let sub = "00000000-1111-2222-3333-444444444444";
        let rg_a = json!({
            "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
            "name": "rg-demo",
            "type": "microsoft.resources/subscriptions/resourcegroups",
            "location": "koreacentral",
            "subscriptionId": sub,
            "properties": { "provisioningState": "Succeeded" }
        });
        let (recs_a, _) = project_arg_row(&rg_a);
        let fp_from_existing = existing_row_fingerprint(&recs_a[0].envelope_json);
        assert_eq!(recs_a[0].compare_fingerprint, fp_from_existing);

        let rg_b = json!({
            "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
            "name": "rg-demo",
            "type": "microsoft.resources/subscriptions/resourcegroups",
            "location": "koreacentral",
            "subscriptionId": sub,
            "properties": { "provisioningState": "Succeeded" },
            "tags": { "owner": "ops" }
        });
        let (recs_b, _) = project_arg_row(&rg_b);
        assert_ne!(recs_a[0].compare_fingerprint, recs_b[0].compare_fingerprint);
    }
}
