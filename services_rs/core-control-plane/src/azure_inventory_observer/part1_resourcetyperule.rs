// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_resourcetyperule` split from `azure_inventory_observer`.

#[allow(unused_imports)]
use super::*;
use super::cycle_lock::{restarts_deep_interval, CycleLock, CycleOutcome};
use super::outcome::{
    persist_campaign_state, ObserverFailure, TerminalOutcome,
    IDENTITY_ERROR_PREFIX,
};

pub const AZURE_ARM_BASE_URL: &str = "https://management.azure.com";
pub const AZURE_ARM_RESOURCE_SCOPE: &str = "https://management.azure.com/";
pub const OBSERVER_SOURCE_IDENTITY: &str = "fdai.delivery.azure_inventory_observer";
pub const OBSERVER_STATUS_KV_KEY: &str = "inventory-observer:latest-status";
pub const DEFAULT_FAST_OBSERVE_INTERVAL_SECS: u64 = 30;
pub(super) const MIN_FAST_OBSERVE_INTERVAL_SECS: u64 = 3;
pub(super) const MAX_FAST_OBSERVE_INTERVAL_SECS: u64 = 60;
pub const DEFAULT_SYNC_INTERVAL_SECS: u64 = 60;
pub(super) const MIN_SYNC_INTERVAL_SECS: u64 = 15;
pub(super) const MAX_SYNC_INTERVAL_SECS: u64 = 3_600;
pub(super) const ARG_PAGE_SIZE: usize = 1_000;
pub(super) const ARG_MAX_PAGES: usize = 128;
pub(super) const ARM_LIST_MAX_PAGES: usize = 64;
pub(super) const SSE_BROADCAST_CAPACITY: usize = 128;
pub(super) const MAX_RECENT_CYCLES: usize = 24;
pub(super) const MAX_ARM_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
pub(super) const ARM_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
pub(super) const MAX_PROPS_BYTES: usize = 65_536;

pub(super) const RESOURCE_TYPES_YAML: &str =
    include_str!("../../../../rule-catalog/vocabulary/resource-types.yaml");

pub(super) const RESOURCE_CONTAINERS_KQL: &str = concat!(
    "ResourceContainers ",
    "| where type =~ 'microsoft.resources/subscriptions' ",
    "or type =~ 'microsoft.resources/subscriptions/resourcegroups' ",
    "| project id, name, type, location, subscriptionId, resourceGroup, properties, tags"
);

pub(super) const RESOURCES_KQL: &str = concat!(
    "Resources ",
    "| project id, name, type, kind, location, subscriptionId, resourceGroup, properties, tags, sku, identity, zones"
);

pub(super) const AUTHORIZATION_RESOURCES_KQL: &str = concat!(
    "AuthorizationResources ",
    "| where type =~ 'microsoft.authorization/roleassignments' ",
    "or type =~ 'microsoft.authorization/roledefinitions' ",
    "| project id, name, type, subscriptionId, resourceGroup, properties"
);

/// Resource types that are nested sub-resources or populated by specialized collectors
/// rather than the top-level ARG `Resources` table. Never tombstone these from a
/// `Resources`-only completeness pass.
pub(super) const NON_TOP_LEVEL_RESOURCE_TYPES: &[&str] = &[
    "subscription",
    "resource-group",
    "authorization.role-assignment",
    "authorization.role-definition",
    "network.subnet",
    "network.private-dns-zone-group",
    "network.private-dns-zone-link",
    "kubernetes-node-pool",
    "llm-model-deployment",
    "compute.vm-extension",
    "compute.vm-run-command",
];

#[derive(Clone, Debug)]
pub(super) struct ResourceTypeRule {
    pub(super) neutral_id: String,
    pub(super) kind_tokens: Vec<String>,
}

pub(super) static ARM_TYPE_CATALOG: OnceLock<HashMap<String, Vec<ResourceTypeRule>>> = OnceLock::new();

pub(super) fn arm_type_catalog() -> &'static HashMap<String, Vec<ResourceTypeRule>> {
    ARM_TYPE_CATALOG.get_or_init(|| parse_resource_types_yaml(RESOURCE_TYPES_YAML))
}

pub(super) fn parse_inline_yaml_list(raw: &str) -> Vec<String> {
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

pub(super) fn parse_resource_types_yaml(yaml: &str) -> HashMap<String, Vec<ResourceTypeRule>> {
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
    /// Cycles skipped because another process held the cycle lock. A skip leaves every
    /// outcome field above as the last completed or failed cycle of this process left it.
    #[serde(default)]
    pub skipped_cycles: u64,
    #[serde(default)]
    pub last_skipped_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InventoryStreamEvent {
    pub event_kind: String,
    pub lane: String,
    pub emitted_at: String,
    pub delta_total: usize,
    #[serde(default)]
    pub changed_resource_ids: Vec<String>,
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
        let enabled = fdai_contracts::runtime_settings::var("FDAI_AZURE_INVENTORY_OBSERVER_ENABLED")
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

        let fast_interval_secs = fdai_contracts::runtime_settings::var("FDAI_AZURE_FAST_OBSERVE_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_FAST_OBSERVE_INTERVAL_SECS)
            .clamp(MIN_FAST_OBSERVE_INTERVAL_SECS, MAX_FAST_OBSERVE_INTERVAL_SECS);

        let interval_secs = fdai_contracts::runtime_settings::var("FDAI_AZURE_INVENTORY_SYNC_INTERVAL_SECS")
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
pub(super) struct CachedArmToken {
    pub(super) token: String,
    /// Azure CLI and the managed identity can give a token that ends soon.
    pub(super) use_until: Instant,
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

pub(super) type SubscriptionsCache = Arc<RwLock<Option<(Instant, Vec<String>)>>>;

/// Minimum cooldown between forced ARM token refreshes triggered by HTTP `403` (PIM / new RBAC).
pub(super) const TOKEN_403_REFRESH_COOLDOWN_SECS: u64 = 300;

#[derive(Clone)]
pub struct AzureInventoryObserverState {
    pub config: Arc<ObserverConfig>,
    pub snapshot: Arc<RwLock<InventoryObserverSnapshot>>,
    pub(super) sync_in_flight: Arc<AtomicBool>,
    pub(super) token_cache: Arc<RwLock<Option<CachedArmToken>>>,
    pub(super) last_403_refresh_epoch_secs: Arc<std::sync::atomic::AtomicU64>,
    pub(super) subscriptions_cache: SubscriptionsCache,
    pub(super) setting_reads: super::setting_reads::SettingReadCache,
    pub(super) discovery: super::DiscoveryProgress,
    pub(super) events_tx: broadcast::Sender<InventoryStreamEvent>,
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
            last_403_refresh_epoch_secs: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            subscriptions_cache: Arc::new(RwLock::new(None)),
            setting_reads: super::setting_reads::SettingReadCache::default(),
            discovery: super::DiscoveryProgress::default(),
            events_tx,
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<InventoryStreamEvent> {
        self.events_tx.subscribe()
    }

    pub(super) async fn acquire_cached_arm_token(&self, force_refresh: bool) -> Result<String, String> {
        if !force_refresh {
            if let Some(cached) = self.token_cache.read().await.as_ref() {
                if Instant::now() < cached.use_until {
                    return Ok(cached.token.clone());
                }
            }
        }
        let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
        let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
        let token = adapter
            .acquire_bearer_token(AZURE_ARM_RESOURCE_SCOPE, imds_override.as_deref())
            .await?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        *self.token_cache.write().await = Some(CachedArmToken {
            token: token.clone(),
            use_until: Instant::now() + crate::azure_log_observer::compute_token_cache_ttl(&token, now),
        });
        Ok(token)
    }

    pub(super) async fn load_saved_scope_specs(&self) -> Vec<super::AuthorizedScopeSpec> {
        let Some(dsn) = self.config.database_url.as_deref() else {
            return Vec::new();
        };
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return Vec::new();
        };
        let res = PgWireClient::query_once(
            &pg_cfg,
            "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
        )
        .await;
        let Ok(q) = res else {
            return Vec::new();
        };
        let Some(raw) = q
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
        else {
            return Vec::new();
        };
        super::parse_saved_azure_scope_specs(raw)
    }

    async fn load_saved_scope_subscriptions(&self) -> Vec<String> {
        self.load_saved_scope_specs()
            .await
            .into_iter()
            .map(|s| s.subscription_id)
            .collect()
    }

    pub(super) async fn resolve_subscriptions(&self, arm_base: &str, token: &str) -> Result<Vec<String>, String> {
        if let Some((ts, subs)) = self.subscriptions_cache.read().await.as_ref() {
            if ts.elapsed() < Duration::from_secs(60) && !subs.is_empty() {
                return Ok(subs.clone());
            }
        }
        let saved = self.load_saved_scope_subscriptions().await;
        if !saved.is_empty() {
            *self.subscriptions_cache.write().await = Some((Instant::now(), saved.clone()));
            return Ok(saved);
        }
        if !self.config.subscription_ids.is_empty() {
            return Ok(self.config.subscription_ids.clone());
        }
        let subs = discover_enabled_subscriptions(
            arm_base,
            token,
            self.config.allow_loopback_test,
        )
        .await?;
        if !subs.is_empty() {
            *self.subscriptions_cache.write().await = Some((Instant::now(), subs.clone()));
        }
        Ok(subs)
    }

    pub async fn run_sync_once(&self) -> Result<CycleOutcome, String> {
        self.run_sync_lane(SyncLane::ArgDeep).await
    }

    pub async fn run_fast_sync_once(&self) -> Result<CycleOutcome, String> {
        self.run_sync_lane(SyncLane::ArmFast).await
    }

    pub async fn run_sync_lane(&self, lane: SyncLane) -> Result<CycleOutcome, String> {
        if self
            .sync_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(CycleOutcome::Skipped(self.snapshot.read().await.clone()));
        }
        let _guard = SyncFlightGuard(&self.sync_in_flight);

        // Every lane writes the same rows, so one lock covers both.
        let Some(lock) = self.admit_cycle().await else {
            return Ok(CycleOutcome::Skipped(self.record_skip().await));
        };

        self.decide_first_discovery().await;

        let started_ms = current_unix_ms();
        let started_iso = format_utc_rfc3339_now();
        let mut prev_seed = {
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
                cycle_lock: None,
            }
        };

        let outcome = match lock {
            Ok(lock) => {
                prev_seed.cycle_lock = lock;
                self.execute_lane_with_retry(lane, &prev_seed).await
            }
            Err(error) => Err(CycleError::from(error)),
        };
        let completed_ms = current_unix_ms();
        let completed_iso = format_utc_rfc3339_now();

        let result = match outcome {
            Ok(report) => {
                self.discovery.lane_finished(lane);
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
                    changed_resource_ids: report.changed_resource_ids.clone(),
                    snapshot: snap.clone(),
                });
                Ok(snap)
            }
            Err(cycle) => {
                let failure = ObserverFailure::classify(&cycle.error);
                self.discovery.lane_failed(lane, failure);
                let summary = failure.summary();
                let snap = {
                    let mut s = self.snapshot.write().await;
                    s.running = false;
                    s.last_sync_lane = String::from(lane.as_str());
                    s.last_completed_epoch_ms = Some(completed_ms);
                    s.last_completed_at = Some(completed_iso.clone());
                    s.last_status = String::from("error");
                    s.last_error = Some(summary.clone());
                    s.clone()
                };
                // Honest status (C5): update observation-campaign:source:inventory on total cycle failure
                // so stale `healthy/ready` never masks broken RBAC/token/ARM access.
                // A cycle that lost its lock writes nothing: another process may own the state now.
                let may_write = prev_seed.ensure_cycle_lock().await.is_ok();
                if let Some(dsn) = self.config.database_url.as_deref().filter(|_| may_write) {
                    if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
                        if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                            let mut reason_codes = vec![failure.code()];
                            reason_codes.extend(cycle.fallback_from.map(ObserverFailure::code));
                            let fail_val = json!({
                                "source_id": "inventory",
                                "domain": "inventory",
                                "status": "degraded",
                                "coverage": "unreachable",
                                "freshness": "unavailable",
                                "owner_agent": "Huginn",
                                "lane": lane.as_str(),
                                "reason_codes": reason_codes,
                                "failures": [failure.to_json()],
                                "fallback_from": cycle.fallback_from.map(ObserverFailure::to_json),
                                "error": summary,
                                "observed_at": completed_iso,
                            });
                            if let Err(err) = persist_campaign_state(
                                &mut client,
                                fail_val,
                                TerminalOutcome::Failure,
                            )
                            .await
                            {
                                eprintln!("[azure-inventory-observer] {err}");
                            }
                            let _ = client.terminate().await;
                        }
                    }
                }
                let _ = self.events_tx.send(InventoryStreamEvent {
                    event_kind: String::from("error"),
                    lane: String::from(lane.as_str()),
                    emitted_at: completed_iso,
                    delta_total: 0,
                    changed_resource_ids: Vec::new(),
                    snapshot: snap,
                });
                Err(summary)
            }
        };
        if let Some(lock) = prev_seed.cycle_lock.take() {
            lock.release().await;
        }
        result.map(CycleOutcome::Completed)
    }

    pub(super) async fn execute_lane_with_retry(
        &self,
        lane: SyncLane,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, CycleError> {
        let identity_error = |err: String| format!("{IDENTITY_ERROR_PREFIX}{err}");
        let token = self
            .acquire_cached_arm_token(false)
            .await
            .map_err(identity_error)?;
        match self.execute_lane(lane, &token, seed).await {
            Err(cycle) if cycle.error.contains("ARM HTTP 401") => {
                let refreshed = self
                    .acquire_cached_arm_token(true)
                    .await
                    .map_err(identity_error)?;
                self.execute_lane(lane, &refreshed, seed).await
            }
            Err(cycle) if cycle.error.contains("ARM HTTP 403") => {
                // P1: Allow bounded 1-shot token refresh on HTTP 403 (max once per 5m cooldown)
                // so newly activated PIM roles or fresh RBAC assignments take effect immediately.
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let prev = self.last_403_refresh_epoch_secs.load(Ordering::Relaxed);
                if now_secs.saturating_sub(prev) >= TOKEN_403_REFRESH_COOLDOWN_SECS
                    && self
                        .last_403_refresh_epoch_secs
                        .compare_exchange(prev, now_secs, Ordering::SeqCst, Ordering::Relaxed)
                        .is_ok()
                {
                    if let Ok(refreshed) = self.acquire_cached_arm_token(true).await {
                        return self.execute_lane(lane, &refreshed, seed).await;
                    }
                }
                Err(cycle)
            }
            other => other,
        }
    }

    async fn execute_lane(
        &self,
        lane: SyncLane,
        token: &str,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, CycleError> {
        match lane {
            SyncLane::ArmFast => Ok(self.execute_arm_fast_cycle(token, seed, None).await?),
            SyncLane::ArgDeep => self.execute_arg_deep_cycle(token, seed).await,
        }
    }

    pub fn spawn_background_loop(&self) {
        if !self.config.enabled || self.config.database_url.is_none() {
            return;
        }
        self.spawn_state_watch();
        let state = self.clone();
        let fast_interval = Duration::from_secs(self.config.fast_interval_secs);
        let deep_interval = Duration::from_secs(self.config.interval_secs);
        crate::keep_running::keep_running("azure-inventory-observer", move || {
            let state = state.clone();
            async move {
            let mut last_deep = Instant::now()
                .checked_sub(deep_interval)
                .unwrap_or_else(Instant::now);
            loop {
                // Always run strong-consistency ARM fast lane first so newly created/deleted
                // resource groups and resources appear immediately without ARG indexing lag.
                let fast_had_delta = match state.run_sync_lane(SyncLane::ArmFast).await {
                    Ok(CycleOutcome::Skipped(_)) => false,
                    Ok(CycleOutcome::Completed(snap)) => {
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
                    let deep = state.run_sync_lane(SyncLane::ArgDeep).await;
                    if restarts_deep_interval(&deep) {
                        last_deep = Instant::now();
                    }
                    match deep {
                        Ok(CycleOutcome::Skipped(_)) => {}
                        Ok(CycleOutcome::Completed(snap)) => {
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
                            eprintln!("[azure-inventory-observer] arg-deep error: {err}");
                        }
                    }
                }

                tokio::time::sleep(fast_interval).await;
            }
        }
        });
    }
}

pub(super) struct SyncFlightGuard<'a>(&'a AtomicBool);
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
        .route(
            "/internal/inventory/observer/discovery",
            get(super::discovery_progress::handle_discovery),
        )
        .route(
            "/internal/inventory/observer/discovery/subscription",
            get(super::discovery_progress::handle_discovery_subscription),
        )
        .route(
            "/internal/inventory/observer/azure-scope/subscriptions",
            get(super::scope_proxy::handle_azure_scope_subscriptions),
        )
        .route(
            "/internal/inventory/observer/azure-scope/resource-groups",
            get(super::scope_proxy::handle_azure_scope_resource_groups),
        )
        .route("/internal/azure/read", post(super::azure_reads::handle_azure_read))
        .route("/internal/change/judge", post(super::change_judgment::handle_judge))
        .with_state(state)
}

pub(crate) fn observer_window(
    snap: &InventoryObserverSnapshot,
    now_epoch_ms: i64,
) -> ObserverWindow {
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
    ObserverWindow {
        elapsed_secs,
        covered_secs,
        poll_secs,
        has_error: snap.last_error.is_some(),
        lineage_valid,
    }
}

/// Compute Higher-Order Thought (HOT) coverage, freshness, and lineage health for the
/// Azure Inventory Observer (`Heimdall`, `execution_authority = false`).
#[must_use]
pub fn compute_inventory_observer_hot_health(
    snap: &InventoryObserverSnapshot,
    now_epoch_ms: i64,
) -> fdai_domain_core::higher_order_monitor::HotObserverHealthContract {
    let window = observer_window(snap, now_epoch_ms);
    let last_age_secs = snap
        .last_completed_epoch_ms
        .map(|ms| ((now_epoch_ms - ms) as f64) / 1000.0);
    fdai_domain_core::higher_order_monitor::evaluate_observer_hot_health(
        "azure-inventory-observer",
        window.elapsed_secs,
        window.covered_secs,
        last_age_secs,
        window.poll_secs,
        window.has_error,
        snap.observed_resources_count as u64,
        1,
        window.lineage_valid,
        !snap.enabled,
    )
}

pub(super) async fn handle_observer_status(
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
    fdai_http_runtime::json_no_store(StatusCode::OK, payload)
}

pub(super) async fn handle_observer_sync(
    State(state): State<AzureInventoryObserverState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    match state.run_fast_sync_once().await {
        Ok(outcome) => fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({ "ok": true, "skipped": outcome.is_skipped(), "snapshot": outcome.into_snapshot() }),
        ),
        Err(err) => {
            let snap = state.snapshot.read().await.clone();
            fdai_http_runtime::json_no_store(
                StatusCode::BAD_GATEWAY,
                json!({ "ok": false, "error": err, "snapshot": snap }),
            )
        }
    }
}

pub(super) async fn handle_observer_stream(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    let initial = state.snapshot.read().await.clone();
    let initial_ev = InventoryStreamEvent {
        event_kind: String::from("snapshot"),
        lane: initial.last_sync_lane.clone(),
        emitted_at: format_utc_rfc3339_now(),
        delta_total: 0,
        changed_resource_ids: Vec::new(),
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

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    fdai_contracts::digest::sha256_hex_raw(bytes)
}

/// Parse active subscription IDs from `settings:onboarding:azure-scope:v1` JSON payload, including
/// the ones an `autoInclude` scope adds.
#[must_use]
pub fn parse_saved_azure_scope_subscription_ids(raw: &str) -> Vec<String> {
    super::parse_saved_azure_scope_specs(raw)
        .into_iter()
        .map(|spec| spec.subscription_id)
        .collect()
}

#[must_use]
pub fn scope_prefix_for_subscription(subscription_id: &str) -> String {
    let normalized = subscription_id.trim().to_ascii_lowercase();
    let hex = sha256_hex(normalized.as_bytes());
    let prefix = hex.get(..16).unwrap_or(&hex);
    format!("scope-{prefix}")
}

pub(super) fn extract_subscription_from_arm_id(arm_id: &str) -> String {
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

pub(super) fn extract_resource_group_from_arm_id(arm_id: &str) -> String {
    let lower = arm_id.trim().to_ascii_lowercase();
    let marker = "/resourcegroups/";
    if let Some(idx) = lower.find(marker) {
        let rest = &lower[idx + marker.len()..];
        let end = rest.find('/').unwrap_or(rest.len());
        return String::from(&rest[..end]);
    }
    String::new()
}

/// Extracts normalized runtime/engine/TLS/OS version properties from raw ARG `properties`
/// so downstream MSRC CSAF CVE crosswalk evaluation has deterministic version inputs.
pub(super) fn extract_runtime_version_properties(
    arm_type: &str,
    raw_props: &Value,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let rt = arm_type.trim().to_ascii_lowercase();
    let push_str = |out: &mut Vec<(String, Value)>, key: &str, val: Option<&str>| {
        if let Some(v) = val.map(str::trim).filter(|s| !s.is_empty() && s.len() <= 128) {
            out.push((String::from(key), Value::String(String::from(v))));
        }
    };
    if let Some(tls) = raw_props
        .get("minimumTlsVersion")
        .or_else(|| raw_props.get("minimalTlsVersion"))
        .or_else(|| raw_props.pointer("/siteConfig/minTlsVersion"))
        .and_then(Value::as_str)
    {
        let normalized = tls
            .trim()
            .trim_start_matches("TLS")
            .trim_start_matches("tls")
            .replace('_', ".");
        push_str(&mut out, "minimum_tls_version", Some(&normalized));
    }
    if rt.contains("containerservice/managedclusters") {
        push_str(
            &mut out,
            "kubernetes_version",
            raw_props
                .get("currentKubernetesVersion")
                .or_else(|| raw_props.get("kubernetesVersion"))
                .and_then(Value::as_str),
        );
    } else if rt.contains("compute/virtualmachines") && !rt.contains("extensions") {
        let os_ver = raw_props
            .pointer("/storageProfile/imageReference/exactVersion")
            .or_else(|| raw_props.pointer("/storageProfile/imageReference/version"))
            .or_else(|| raw_props.pointer("/extended/instanceView/osVersion"))
            .and_then(Value::as_str);
        push_str(&mut out, "os_build_version", os_ver);
    } else if rt.contains("compute/virtualmachines/extensions") {
        push_str(
            &mut out,
            "type_handler_version",
            raw_props.get("typeHandlerVersion").and_then(Value::as_str),
        );
    } else if rt.contains("sql/servers")
        || rt.contains("sql/managedinstances")
        || rt.contains("azurearcdata/sqlserverinstances")
    {
        push_str(
            &mut out,
            "sql_server_version",
            raw_props
                .get("version")
                .or_else(|| raw_props.get("patchLevel"))
                .and_then(Value::as_str),
        );
    } else if rt.contains("dbforpostgresql") || rt.contains("dbformysql") || rt.contains("cache/redis") {
        push_str(
            &mut out,
            "engine_version",
            raw_props
                .get("version")
                .or_else(|| raw_props.get("redisVersion"))
                .and_then(Value::as_str),
        );
    } else if rt.contains("app/containerapps") {
        push_str(
            &mut out,
            "image_version",
            raw_props
                .pointer("/template/containers/0/image")
                .and_then(Value::as_str),
        );
    } else if rt.contains("web/sites") {
        push_str(
            &mut out,
            "runtime_version",
            raw_props
                .pointer("/siteConfig/linuxFxVersion")
                .or_else(|| raw_props.pointer("/siteConfig/windowsFxVersion"))
                .or_else(|| raw_props.pointer("/siteConfig/netFrameworkVersion"))
                .and_then(Value::as_str),
        );
    }
    out
}

pub(super) fn extract_observed_state(props: &Value) -> Option<String> {
    // AKS keeps the state of a stopped cluster or node pool here, while its provisioning state stays
    // `Succeeded`. `Running` says nothing about a failed update, so the other states decide then.
    let power = props.pointer("/powerState/code").and_then(Value::as_str).map(str::trim);
    if let Some(code) = power.filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("running")) {
        return Some(String::from(code));
    }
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

pub(super) const MAX_HIDDEN_LINKS_PER_RESOURCE: usize = 8;
pub(super) const MAX_HINT_STR_LEN: usize = 256;

pub(super) fn sanitize_bounded_hint_str(raw: &str) -> String {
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
pub(super) fn extract_unverified_telemetry_hints(row: &Value, raw_props: &Value) -> Option<Value> {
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
    // P3: Private AKS / disableLocalAccounts detection for outbound connector onboarding guidance
    let aks_private = raw_props
        .get("apiServerAccessProfile")
        .and_then(|p| p.get("enablePrivateCluster"))
        .and_then(Value::as_bool);
    let aks_no_local = raw_props.get("disableLocalAccounts").and_then(Value::as_bool);
    if let Some(v) = aks_private {
        hints.insert(String::from("aks_private_cluster"), Value::Bool(v));
    }
    if let Some(v) = aks_no_local {
        hints.insert(String::from("aks_disable_local_accounts"), Value::Bool(v));
    }
    if aks_private == Some(true) || aks_no_local == Some(true) {
        hints.insert(String::from("aks_requires_outbound_connector"), Value::Bool(true));
        hints.insert(
            String::from("aks_connector_recommendation"),
            Value::String(String::from("fdai-aks-observer")),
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

pub(super) fn truncate_inner_props(mut inner: serde_json::Map<String, Value>) -> Value {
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
    let mut compact = serde_json::Map::new();
    compact.insert(String::from("_truncated"), Value::Bool(true));
    compact.insert(String::from("resource_id_hint"), name);
    for preserve_key in ["sku", "kind", "identity_type", "identity_principal_id", "_raw_props_sha256", "tags"] {
        if let Some(v) = inner.get(preserve_key) {
            compact.insert(String::from(preserve_key), v.clone());
        }
    }
    Value::Object(compact)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_resource_fingerprint(
    name: &str,
    neutral_type: &str,
    location: &str,
    rg_lower: &str,
    state: Option<&str>,
    tags: Option<&Value>,
    provisioning_state: Option<&str>,
    props: Option<&Value>,
    sku: Option<&Value>,
    kind: &str,
    identity_type: Option<&str>,
    precomputed_props_sha256: Option<&str>,
) -> String {
    let props_digest = precomputed_props_sha256
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            props
                .filter(|v| !v.is_null())
                .and_then(|v| serde_json::to_vec(v).ok())
                .map(|b| sha256_hex(&b))
                .unwrap_or_default()
        });
    let sku_digest = sku
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::to_vec(v).ok())
        .map(|b| sha256_hex(&b))
        .unwrap_or_default();
    let payload = json!({
        "name": name,
        "type": neutral_type,
        "kind": kind,
        "location": location,
        "rg": rg_lower,
        "state": state.unwrap_or(""),
        "provisioningState": provisioning_state.unwrap_or(""),
        "identityType": identity_type.unwrap_or(""),
        "tags": tags.cloned().unwrap_or_else(|| json!({})),
        "sku_sha256": sku_digest,
        "props_sha256": props_digest,
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    sha256_hex(&bytes)
}

const SUBNET_PART: (&str, &str) = ("network.subnet", "Microsoft.Network/virtualNetworks/subnets");
const NODE_POOL_PART: (&str, &str) =
    ("kubernetes-node-pool", "Microsoft.ContainerService/managedClusters/agentPools");

/// A part that Azure describes only inside `parent`, with the `contains` link from it.
fn project_part(
    parent: &ProjectedResource,
    arm_id: &str,
    name: &str,
    (neutral_type, provider_type): (&str, &str),
    props: Value,
) -> (ProjectedResource, ProjectedLink) {
    let neutral_id = to_neutral_id(arm_id);
    let of_parent = |key: &str| parent.envelope_json["properties"][key].as_str().unwrap_or("");
    let location = of_parent("location");
    let mut inner = json!({
        "kind": "",
        "name": name,
        "region": location,
        "location": location,
        "parent_id": parent.neutral_id,
        "properties": props,
        "providerType": provider_type,
        "resourceGroup": of_parent("resource_group"),
        "resource_group": of_parent("resource_group"),
        "subscriptionId": of_parent("subscriptionId"),
    });
    if neutral_type != SUBNET_PART.0 {
        inner["providerRef"] = json!(arm_id);
        if let Some(state) = extract_observed_state(&inner["properties"]) {
            inner["state"] = json!(state);
            inner["status"] = json!(state);
        }
    }
    let envelope = json!({
        "id": neutral_id,
        "name": name,
        "type": neutral_type,
        "location": location,
        "parent_id": parent.neutral_id,
        "properties": inner,
    });
    let link = ProjectedLink {
        from_id: parent.neutral_id.clone(),
        from_type: parent.neutral_type.clone(),
        link_type: String::from("contains"),
        to_id: neutral_id.clone(),
        to_type: String::from(neutral_type),
    };
    let part = ProjectedResource {
        neutral_id,
        neutral_type: String::from(neutral_type),
        scope_prefix: parent.scope_prefix.clone(),
        parent_id: Some(parent.neutral_id.clone()),
        provider_ref: String::from(arm_id),
        compare_fingerprint: existing_row_fingerprint(&envelope),
        envelope_json: envelope,
    };
    (part, link)
}

/// Digest that shows whether what Azure returned for a resource changed.
pub(super) fn raw_props_digest(stored_props: &Value, zones: Option<&Value>, principal: Option<&str>) -> String {
    // Hash the zones and the principal too, so a stored row without them is refreshed.
    match (zones, principal) {
        (None, None) => serde_json::to_vec(stored_props),
        (Some(zones), None) => serde_json::to_vec(&(stored_props, zones)),
        _ => serde_json::to_vec(&(stored_props, zones, principal)),
    }
    .ok()
    .map(|bytes| sha256_hex(&bytes))
    .unwrap_or_default()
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
    // What is stored, hashed, compared and sent on never holds a value that can be a secret.
    let stored_props = super::hidden_values::without_secrets(&raw_props);
    inner.insert(String::from("properties"), stored_props.clone());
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
    let principal = row.pointer("/identity/principalId").and_then(Value::as_str);
    for (key, value) in [("identity_type", row.pointer("/identity/type").and_then(Value::as_str)), ("identity_principal_id", principal)] {
        inner.extend(value.map(|v| (String::from(key), json!(v))));
    }
    // The zone rules read `zones`, which ARM keeps outside `properties` and reports as null for a
    // resource without zones.
    let zones = matches!(neutral_type.as_str(), "compute.vm-scale-set" | "cache")
        .then(|| row.get("zones"))
        .flatten()
        .map(|z| if z.is_array() { z.clone() } else { json!([]) });
    if let Some(zones) = &zones {
        inner.insert(String::from("zones"), zones.clone());
    }
    if let Some(st) = &observed_state {
        inner.insert(String::from("state"), Value::String(st.clone()));
        inner.insert(String::from("status"), Value::String(st.clone()));
    }
    if let Some(hints) = extract_unverified_telemetry_hints(row, &raw_props) {
        inner.insert(String::from("unverified_telemetry_hints"), hints);
    }
    for (vk, vv) in extract_runtime_version_properties(raw_type, &raw_props) {
        inner.entry(vk).or_insert(vv);
    }

    let raw_props_sha256 = raw_props_digest(&stored_props, zones.as_ref(), principal);
    if !raw_props_sha256.is_empty() {
        inner.insert(
            String::from("_raw_props_sha256"),
            Value::String(raw_props_sha256.clone()),
        );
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

    // A record cut to its size limit is compared by what is stored of it.
    let envelope = Value::Object(envelope);
    let fp = existing_row_fingerprint(&envelope);

    let mut out_resources = vec![ProjectedResource {
        neutral_id: neutral_id.clone(),
        neutral_type: neutral_type.clone(),
        scope_prefix: scope_prefix.clone(),
        parent_id: parent_id.clone(),
        provider_ref: String::from(raw_id),
        envelope_json: envelope,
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

    // Distill cross-resource operational topology edges (`attached_to`, `depends_on`).
    out_links.extend(extract_resource_topology_links(
        row,
        &raw_props,
        &neutral_id,
        &neutral_type,
    ));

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
                let s_props = subnet
                    .get("properties")
                    .cloned()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                let part = project_part(&out_resources[0], s_id, s_name, SUBNET_PART, s_props);
                out_links.extend(extract_subnet_topology_links(
                    part.0.envelope_json.pointer("/properties/properties").unwrap_or(&Value::Null),
                    &part.0.neutral_id,
                ));
                out_resources.push(part.0);
                out_links.push(part.1);
            }
        }
    }

    // Azure lists the node pools of a cluster only inside the cluster.
    if neutral_type == "kubernetes-cluster" {
        let pools = raw_props.get("agentPoolProfiles").and_then(Value::as_array);
        for pool in pools.into_iter().flatten() {
            let Some(pool_name) =
                pool["name"].as_str().map(str::trim).filter(|pool_name| !pool_name.is_empty())
            else {
                continue;
            };
            let pool_id = format!("{}/agentPools/{pool_name}", raw_id.trim_end_matches('/'));
            let part = project_part(&out_resources[0], &pool_id, pool_name, NODE_POOL_PART, pool.clone());
            out_links.extend(extract_resource_topology_links(
                &Value::Null,
                pool,
                &part.0.neutral_id,
                &part.0.neutral_type,
            ));
            out_resources.push(part.0);
            out_links.push(part.1);
        }
    }

    (out_resources, out_links)
}

#[derive(Debug, Default)]
pub(super) struct TelemetrySeed {
    pub(super) started_ms: i64,
    pub(super) cycle_seq: u64,
    pub(super) lanes: ObserverLanesSnapshot,
    pub(super) recent_cycles: Vec<LaneCycleRecord>,
    /// `None` only when no database is configured or the lock was never taken.
    pub(super) cycle_lock: Option<CycleLock>,
}

#[derive(Clone, Debug)]
pub(super) struct SyncCycleReport {
    pub(super) cycle_seq: u64,
    pub(super) duration_ms: u64,
    pub(super) subscriptions_observed: usize,
    pub(super) observed_resources_count: usize,
    pub(super) observed_resource_groups_count: usize,
    pub(super) observed_role_assignments_count: usize,
    pub(super) inserted_count: usize,
    pub(super) updated_count: usize,
    pub(super) deleted_count: usize,
    pub(super) links_upserted_count: usize,
    pub(super) journal_entries_written: usize,
    pub(super) db_azure_resources_total: i64,
    pub(super) db_resource_groups_total: i64,
    pub(super) lanes: ObserverLanesSnapshot,
    pub(super) recent_cycles: Vec<LaneCycleRecord>,
    pub(super) changed_resource_ids: Vec<String>,
    /// Scopes whose deletions the mass deletion guard holds back.
    pub(super) frozen_scopes: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub(super) struct ArgQueryPageResult {
    pub(super) rows: Vec<Value>,
    pub(super) complete: bool,
    /// Why `complete` is false.
    pub(super) constraints: Vec<ObserverFailure>,
}

/// A failed cycle. `error` is classified before anything leaves the cycle.
#[derive(Debug)]
pub(super) struct CycleError {
    pub(super) error: String,
    /// The Resource Graph failure that led to the ARM attempt which then failed.
    pub(super) fallback_from: Option<ObserverFailure>,
}

impl From<String> for CycleError {
    fn from(error: String) -> Self {
        Self {
            error,
            fallback_from: None,
        }
    }
}

pub(super) async fn send_arm_json(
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

    for attempt in 0..crate::azure_log_observer_telemetry::MAX_AZURE_HTTP_ATTEMPTS {
        let mut req = Request::builder()
            .method(method.clone())
            .uri(url)
            .header("Authorization", format!("Bearer {bearer_token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        if crate::azure_log_observer_telemetry::is_cost_query(url) {
            let (name, client) = crate::azure_log_observer_telemetry::COST_CLIENT;
            req = req.header(name, client);
        }
        let req = req
            .body(Full::new(payload.clone()))
            .map_err(|e| format!("failed to build ARM request: {e}"))?;

        crate::activity_log_pace::take_turn(url).await;
        let resp = tokio::time::timeout(ARM_REQUEST_TIMEOUT, client.request(req))
            .await
            .map_err(|_| String::from("ARM request timed out"))?
            .map_err(|e| format!("ARM request failed: {e}"))?;

        let status = resp.status();
        let retry_after = crate::azure_log_observer_telemetry::retry_after_of(resp.headers());
        let quota_reset = resp
            .headers()
            .get("x-ms-user-quota-resets-after")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let collected = tokio::time::timeout(
            ARM_REQUEST_TIMEOUT,
            Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES).collect(),
        )
        .await
        .map_err(|_| String::from("ARM response body timed out"))?
        .map_err(|e| format!("ARM response read error: {e}"))?;
        let bytes = collected.to_bytes();

        if status.is_success() {
            return serde_json::from_slice(&bytes)
                .map_err(|e| format!("ARM JSON decode error: {e}"));
        }
        let code = status.as_u16();
        if code == 429 {
            crate::activity_log_pace::was_refused(url);
        }
        if crate::azure_log_observer_telemetry::is_retryable_azure_status(code)
            && attempt + 1 < crate::azure_log_observer_telemetry::MAX_AZURE_HTTP_ATTEMPTS
        {
            let wait_secs = crate::azure_log_observer_telemetry::parse_retry_after_secs(
                retry_after.as_deref(),
                quota_reset.as_deref(),
                attempt,
            );
            tokio::time::sleep(Duration::from_secs(wait_secs)).await;
            continue;
        }
        let preview = String::from_utf8_lossy(&bytes);
        // Resource Graph says what is wrong with a query only behind a long text.
        let snippet: String = preview.chars().take(if code == 400 { 4_000 } else { 240 }).collect();
        return Err(format!("ARM HTTP {status}: {snippet}"));
    }

    Err(String::from("ARM request exhausted retry attempts"))
}

// Paginated subscription discovery and chunked ARG querying live in `part3_topology_links`.

#[derive(Clone, Debug)]
pub(super) struct ExistingRowMeta {
    pub(super) neutral_type: String,
    pub(super) fingerprint: String,
    pub(super) updated_recently: bool,
    /// Whether its Azure properties were read, which only Resource Graph returns.
    pub(super) has_properties: bool,
    /// Whether Azure is deleting it.
    pub(super) being_deleted: bool,
    pub(super) state: String,
    /// The stored revision when the row was read. `None` when the row must not be compared by it.
    pub(super) revision: Option<i64>,
}
