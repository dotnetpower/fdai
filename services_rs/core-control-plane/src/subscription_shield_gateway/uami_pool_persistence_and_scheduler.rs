// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL `UNNEST` Batch Persistence & Opt-In 20-UAMI ARG Delta Background Scheduler.
//!
//! Keeps `uami_pool_routes.rs` within SRP ceilings while providing:
//! 1. Injection-safe PostgreSQL `UNNEST` bulk upsert persistence for ARG `ResourceChanges` batches
//!    when `FDAI_DATABASE_URL` / `FDAI_STATE_STORE_DSN` is configured.
//! 2. Opt-in background 20-UAMI sharded ARG delta polling on `core-control-plane` startup
//!    (`FDAI_ARG_POLL_INTERVAL_SECS`, `FDAI_ARG_HUB_SUBSCRIPTION_ID`, `FDAI_ARG_UAMI_CLIENT_IDS`,
//!    and `FDAI_ARG_TARGET_SUBSCRIPTIONS` / `FDAI_AZURE_SUBSCRIPTION_IDS`), reusing the exact same
//!    collection, AP-15/INV evaluation, Ontology/Rung-3/HOT, and Operator sync pipeline as HTTP.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use fdai_contracts::subscription_security::{
    ArgUamiIdentitySpec, ArgUamiPoolConfig, MAX_ARG_UAMI_POOL_SIZE,
    SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::Serialize;

use crate::subscription_shield_collector::ArgUnnestUpsertBatch;

use super::{is_valid_subscription_id, SubscriptionShieldGatewayState};

pub const MIN_ARG_POOL_POLL_INTERVAL_SECS: u64 = 5;
pub const MAX_ARG_POOL_POLL_INTERVAL_SECS: u64 = 300;
pub const DEFAULT_ARG_POOL_MAX_PAGES_PER_WORKER: usize = 4;

pub const ARG_DELTA_TABLE_DDL: &str = "\
CREATE TABLE IF NOT EXISTS shield_arg_resource_changes (\
    subscription_id TEXT NOT NULL,\
    resource_id TEXT NOT NULL,\
    resource_type TEXT NOT NULL,\
    change_type TEXT NOT NULL,\
    observed_at_ms BIGINT NOT NULL,\
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),\
    PRIMARY KEY (subscription_id, resource_id, change_type, observed_at_ms)\
);";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArgUnnestPersistReceipt {
    pub status: String,
    pub batches_persisted: usize,
    pub rows_persisted: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ArgPoolSchedulerTelemetry {
    pub enabled: bool,
    pub poll_interval_secs: Option<u64>,
    pub uami_count: usize,
    pub target_subscriptions_count: usize,
    pub cycles_completed: u64,
    pub last_cycle_at_ms: Option<i64>,
    pub last_records_collected: usize,
    pub last_error: Option<String>,
}

static ARG_POOL_SCHEDULER_TELEMETRY: OnceLock<RwLock<ArgPoolSchedulerTelemetry>> = OnceLock::new();

fn scheduler_telemetry_store() -> &'static RwLock<ArgPoolSchedulerTelemetry> {
    ARG_POOL_SCHEDULER_TELEMETRY.get_or_init(|| RwLock::new(ArgPoolSchedulerTelemetry::default()))
}

#[must_use]
pub fn current_arg_pool_scheduler_telemetry() -> ArgPoolSchedulerTelemetry {
    scheduler_telemetry_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn update_scheduler_telemetry<F: FnOnce(&mut ArgPoolSchedulerTelemetry)>(f: F) {
    if let Ok(mut g) = scheduler_telemetry_store().write() {
        f(&mut g);
    }
}

/// Builds an injection-safe PostgreSQL `UNNEST` bulk upsert SQL statement for one
/// `ArgUnnestUpsertBatch`. Rejects empty or misaligned column vectors fail-closed.
pub fn build_arg_unnest_upsert_sql(
    batch: &ArgUnnestUpsertBatch,
    observed_at_ms: i64,
) -> Result<String, &'static str> {
    let n = batch.resource_ids.len();
    if n == 0 {
        return Err("arg unnest batch must not be empty");
    }
    if batch.subscription_ids.len() != n
        || batch.resource_types.len() != n
        || batch.change_types.len() != n
    {
        return Err("arg unnest batch columns must have identical lengths");
    }
    let quote_arr = |vals: &[String]| -> String {
        let items: Vec<String> = vals.iter().map(|v| pg_quote_literal(v.trim())).collect();
        format!("ARRAY[{}]::text[]", items.join(","))
    };
    let subs_arr = quote_arr(&batch.subscription_ids);
    let rids_arr = quote_arr(&batch.resource_ids);
    let rtypes_arr = quote_arr(&batch.resource_types);
    let ctypes_arr = quote_arr(&batch.change_types);
    // One resource can change twice in a batch, and an upsert that repeats a key loses the whole batch.
    Ok(format!(
        "INSERT INTO shield_arg_resource_changes \
            (subscription_id, resource_id, resource_type, change_type, observed_at_ms) \
         SELECT DISTINCT ON (sub_id, res_id, chg_type) \
            sub_id, res_id, res_type, chg_type, {observed_at_ms}::bigint \
         FROM UNNEST({subs_arr}, {rids_arr}, {rtypes_arr}, {ctypes_arr}) \
            AS t(sub_id, res_id, res_type, chg_type) \
         ON CONFLICT (subscription_id, resource_id, change_type, observed_at_ms) \
         DO UPDATE SET resource_type = EXCLUDED.resource_type, recorded_at = NOW();"
    ))
}

/// Persists chunked ARG `ResourceChanges` batches into PostgreSQL via `UNNEST` when
/// `FDAI_DATABASE_URL` (or `FDAI_STATE_STORE_DSN`) is configured. Never panics when unconfigured.
pub async fn persist_arg_unnest_batches_if_configured(
    batches: &[ArgUnnestUpsertBatch],
    observed_at_ms: i64,
) -> ArgUnnestPersistReceipt {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    persist_arg_unnest_batches_to_dsn(dsn.as_deref(), batches, observed_at_ms).await
}

pub(crate) async fn persist_arg_unnest_batches_to_dsn(
    dsn: Option<&str>,
    batches: &[ArgUnnestUpsertBatch],
    observed_at_ms: i64,
) -> ArgUnnestPersistReceipt {
    if batches.is_empty() {
        return ArgUnnestPersistReceipt {
            status: String::from("skipped_empty"),
            batches_persisted: 0,
            rows_persisted: 0,
            error: None,
        };
    }
    let Some(raw_dsn) = dsn.map(str::trim).filter(|s| !s.is_empty()) else {
        return ArgUnnestPersistReceipt {
            status: String::from("skipped_unconfigured"),
            batches_persisted: 0,
            rows_persisted: 0,
            error: None,
        };
    };
    let pg_cfg = match PgConnectionConfig::from_dsn(raw_dsn) {
        Ok(c) => c,
        Err(err) => {
            return ArgUnnestPersistReceipt {
                status: String::from("invalid_dsn"),
                batches_persisted: 0,
                rows_persisted: 0,
                error: Some(err),
            };
        }
    };
    let mut client = match PgWireClient::connect(&pg_cfg).await {
        Ok(c) => c,
        Err(err) => {
            return ArgUnnestPersistReceipt {
                status: String::from("connect_failed"),
                batches_persisted: 0,
                rows_persisted: 0,
                error: Some(err),
            };
        }
    };
    if let Err(err) = client.simple_query(ARG_DELTA_TABLE_DDL).await {
        return ArgUnnestPersistReceipt {
            status: String::from("ddl_failed"),
            batches_persisted: 0,
            rows_persisted: 0,
            error: Some(err),
        };
    }
    if let Err(err) = client.simple_query("BEGIN").await {
        return ArgUnnestPersistReceipt {
            status: String::from("tx_begin_failed"),
            batches_persisted: 0,
            rows_persisted: 0,
            error: Some(err),
        };
    }
    let mut batches_persisted = 0_usize;
    let mut rows_persisted = 0_usize;
    for batch in batches {
        let sql = match build_arg_unnest_upsert_sql(batch, observed_at_ms) {
            Ok(s) => s,
            Err(err) => {
                let _ = client.simple_query("ROLLBACK").await;
                return ArgUnnestPersistReceipt {
                    status: String::from("invalid_batch"),
                    batches_persisted: 0,
                    rows_persisted: 0,
                    error: Some(String::from(err)),
                };
            }
        };
        if let Err(err) = client.simple_query(&sql).await {
            let _ = client.simple_query("ROLLBACK").await;
            return ArgUnnestPersistReceipt {
                status: String::from("upsert_failed"),
                batches_persisted: 0,
                rows_persisted: 0,
                error: Some(err),
            };
        }
        batches_persisted += 1;
        rows_persisted += batch.resource_ids.len();
    }
    if let Err(err) = client.simple_query("COMMIT").await {
        let _ = client.simple_query("ROLLBACK").await;
        return ArgUnnestPersistReceipt {
            status: String::from("commit_failed"),
            batches_persisted: 0,
            rows_persisted: 0,
            error: Some(err),
        };
    }
    ArgUnnestPersistReceipt {
        status: String::from("persisted"),
        batches_persisted,
        rows_persisted,
        error: None,
    }
}

#[derive(Clone, Debug)]
pub struct ArgPoolSchedulerConfig {
    pub pool: ArgUamiPoolConfig,
    pub max_pages_per_worker: usize,
    pub allowed_regions: Vec<String>,
    /// True unless `FDAI_ARG_TARGET_SUBSCRIPTIONS` names the targets: each cycle then covers every
    /// monitored subscription, including those that became readable after Core started.
    pub follow_monitored: bool,
}

impl ArgPoolSchedulerConfig {
    /// Parses opt-in background 20-UAMI ARG delta polling configuration from environment variables.
    /// Returns `None` unless `FDAI_ARG_POLL_INTERVAL_SECS` (`5..=300`),
    /// `FDAI_ARG_HUB_SUBSCRIPTION_ID`, `FDAI_ARG_UAMI_CLIENT_IDS` (`1..=20`), and at least one
    /// valid subscription ID in `FDAI_ARG_TARGET_SUBSCRIPTIONS` (or `FDAI_AZURE_SUBSCRIPTION_IDS`)
    /// are explicitly configured.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Self::from_lookup(|k| fdai_contracts::runtime_settings::var(k).ok())
    }

    pub(crate) fn from_lookup<F: Fn(&str) -> Option<String>>(lookup: F) -> Option<Self> {
        let interval_secs = lookup("FDAI_ARG_POLL_INTERVAL_SECS")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&s| (MIN_ARG_POOL_POLL_INTERVAL_SECS..=MAX_ARG_POOL_POLL_INTERVAL_SECS).contains(&s))?;
        let hub_sub = lookup("FDAI_ARG_HUB_SUBSCRIPTION_ID")
            .map(|s| s.trim().to_string())
            .filter(|s| is_valid_subscription_id(s))?;
        let identities: Vec<ArgUamiIdentitySpec> = lookup("FDAI_ARG_UAMI_CLIENT_IDS")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(MAX_ARG_UAMI_POOL_SIZE)
                    .enumerate()
                    .map(|(idx, cid)| ArgUamiIdentitySpec {
                        name: format!("fdai-arg-reader-{idx:02}"),
                        client_id: String::from(cid),
                        hub_subscription_id: hub_sub.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let explicit_targets = lookup("FDAI_ARG_TARGET_SUBSCRIPTIONS").filter(|s| !s.trim().is_empty());
        let follow_monitored = explicit_targets.is_none();
        let target_raw = explicit_targets
            .or_else(|| lookup("FDAI_AZURE_SUBSCRIPTION_IDS"))?;
        let mut target_subscriptions = Vec::new();
        for tok in target_raw.split(',') {
            let trimmed = tok.trim();
            if is_valid_subscription_id(trimmed)
                && !target_subscriptions
                    .iter()
                    .any(|s: &String| s.eq_ignore_ascii_case(trimmed))
            {
                target_subscriptions.push(String::from(trimmed));
            }
        }
        let max_pages_per_worker = lookup("FDAI_ARG_MAX_PAGES_PER_WORKER")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(DEFAULT_ARG_POOL_MAX_PAGES_PER_WORKER)
            .clamp(1, SAFE_ARG_REQUESTS_PER_5S_PER_UAMI as usize);
        let allowed_regions = lookup("FDAI_ARG_ALLOWED_REGIONS")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        let pool = ArgUamiPoolConfig {
            hub_subscription_id: hub_sub,
            identities,
            target_subscriptions,
            delta_poll_interval_secs: interval_secs,
            max_requests_per_5s_per_uami: SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
        };
        pool.validate().ok()?;
        Some(Self {
            pool,
            max_pages_per_worker,
            allowed_regions,
            follow_monitored,
        })
    }
}

/// Opt-in periodic 20-UAMI sharded ARG delta scheduler: starts ONLY when `ArgPoolSchedulerConfig`
/// is explicitly configured via env vars and a Tokio runtime is active. Default off so tests and
/// air-gapped deployments never emit unsolicited outbound Azure traffic.
pub fn spawn_arg_uami_pool_scheduler_if_enabled(state: SubscriptionShieldGatewayState) {
    let Some(mut cfg) = ArgPoolSchedulerConfig::from_env() else {
        return;
    };
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let interval_secs = cfg.pool.delta_poll_interval_secs;
    let uami_count = cfg.pool.identities.len();
    let target_subs_count = cfg.pool.target_subscriptions.len();
    update_scheduler_telemetry(|t| {
        t.enabled = true;
        t.poll_interval_secs = Some(interval_secs);
        t.uami_count = uami_count;
        t.target_subscriptions_count = target_subs_count;
    });
    let configured_targets = cfg.pool.target_subscriptions.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            if cfg.follow_monitored {
                let mut targets = crate::observed_subscriptions::monitored(&configured_targets);
                targets.retain(|s| is_valid_subscription_id(s));
                update_scheduler_telemetry(|t| t.target_subscriptions_count = targets.len());
                cfg.pool.target_subscriptions = targets;
            }
            // Auto-discover known AOAI & GPU resource IDs from ledger snapshots so scheduled
            // ARG pool cycles monitor existing AI/GPU workloads instead of passing empty lists.
            let (discovered_aoai_ids, discovered_gpu_ids) = state
                .ledger
                .read()
                .map(|g| {
                    let mut aoai = Vec::new();
                    let mut gpu = Vec::new();
                    for sub in &cfg.pool.target_subscriptions {
                        if let Some(snap) = g.snapshots.get(sub) {
                            for node in &snap.nodes {
                                let rt = node.resource_type.to_ascii_lowercase();
                                if rt.contains("cognitiveservices/accounts") && aoai.len() < 10 {
                                    aoai.push(node.node_id.clone());
                                } else if fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
                                    &rt,
                                    &node.name,
                                    &node.resource_type,
                                ) && gpu.len() < 10
                                {
                                    gpu.push(node.node_id.clone());
                                }
                            }
                        }
                    }
                    (aoai, gpu)
                })
                .unwrap_or_default();
            let req = super::uami_pool_routes::CollectArgPoolHttpRequest {
                pool: cfg.pool.clone(),
                max_pages_per_worker: Some(cfg.max_pages_per_worker),
                aoai_metric_resource_ids: discovered_aoai_ids,
                actor_id_hint: Some(String::from("arg-uami-pool-scheduler")),
                arm_base_override: None,
                imds_override: None,
                allow_loopback_test: false,
                allowed_regions: cfg.allowed_regions.clone(),
                activity_log_events: Vec::new(),
                existing_gpu_resource_ids: discovered_gpu_ids,
                l7_waf_logs: None,
                entra_graph_logs: None,
                entra_signin_csv: None,
                m365_audit_csv: None,
                defender_xdr_alerts: None,
                dataplane_pii_logs: None,
                ddos_logs: None,
                l7_flood_aggregates: None,
                k8s_audit_logs: None,
                ai_agent_logs: None,
            };
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            match super::uami_pool_routes::execute_arg_uami_pool_collection(&state, &req).await {
                Ok(val) => {
                    let rec_cnt = val
                        .get("total_change_records")
                        .and_then(|v| v.as_u64())
                        .and_then(|v| usize::try_from(v).ok())
                        .unwrap_or(0);
                    update_scheduler_telemetry(|t| {
                        t.cycles_completed = t.cycles_completed.saturating_add(1);
                        t.last_cycle_at_ms = Some(now_ms);
                        t.last_records_collected = rec_cnt;
                        t.last_error = None;
                    });
                }
                Err(err) => {
                    update_scheduler_telemetry(|t| {
                        t.last_cycle_at_ms = Some(now_ms);
                        t.last_error = Some(err);
                    });
                }
            }
        }
    });
}

fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Automatic background live Subscription Shield + Entra + Multi-Surface + 148-detector
/// scheduler (`execution_authority = false`). Runs automatically whenever Azure subscriptions
/// are configured (`FDAI_AZURE_SUBSCRIPTION_IDS` / `FDAI_AZURE_SUBSCRIPTION_ID` /
/// `AZURE_SUBSCRIPTION_ID`) unless explicitly disabled (`FDAI_SHIELD_LIVE_OBSERVER_ENABLED=0`).
pub fn spawn_live_shield_observer_if_enabled(state: SubscriptionShieldGatewayState) {
    let enabled = fdai_contracts::runtime_settings::var("FDAI_SHIELD_LIVE_OBSERVER_ENABLED")
        .ok()
        .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no" | "disabled"))
        .unwrap_or(true);
    if !enabled || tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let configured = crate::azure_log_observer_telemetry::parse_all_configured_subscriptions();
    if configured.is_empty() {
        return;
    }
    let interval_secs = fdai_contracts::runtime_settings::var("FDAI_SHIELD_LIVE_OBSERVER_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(120)
        .clamp(30, 3_600);
    tokio::spawn(async move {
        let mut memory = super::shield_memory::ShieldMemory::default();
        // Brief startup stagger so inventory/log observers complete initial bootstrap first.
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            let subs = crate::observed_subscriptions::monitored(&configured);
            memory.load(&state, &subs, now_unix_ms()).await;
            for sub_id in subs.iter().take(super::MAX_TRACKED_SUBSCRIPTIONS) {
                if !is_valid_subscription_id(sub_id) {
                    continue;
                }
                if let Ok((bundle, receipt)) =
                    crate::subscription_shield_collector::collect_subscription_telemetry_live_with_receipt(
                        sub_id,
                        None,
                        false,
                    )
                    .await
                {
                    // Pure computation over every resource. On a worker of the runtime it can hold back
                    // the timers and connections of all other observers and agents.
                    let judged = {
                        let state = state.clone();
                        tokio::task::spawn_blocking(move || {
                            let snap = super::project_azure_inventory_to_snapshot(&bundle);
                            super::evaluate_and_record(&state, snap, None)
                        })
                        .await
                    };
                    if let Ok(Ok(resp)) = judged {
                        super::models_and_ledger::record_multi_surface_coverage(
                            &state,
                            sub_id,
                            receipt.clone(),
                        );
                        state.persist_checkpoint_if_configured();
                        memory.save(&state, sub_id, now_unix_ms()).await;
                        let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                            &state,
                            &resp.assessment,
                        )
                        .await;
                        let _ = super::dynamic_rules_routes::sync_multi_surface_coverage_to_operator_if_configured(
                            &state,
                            sub_id,
                            &receipt,
                        )
                        .await;
                    }
                }
            }
            let now_ms = now_unix_ms();
            let _ = state.sweep_silent_subscriptions_at(now_ms);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn builds_injection_safe_arg_unnest_upsert_sql_and_rejects_mismatched_columns() {
        let batch = ArgUnnestUpsertBatch {
            batch_index: 0,
            subscription_ids: vec![String::from("sub-01"), String::from("sub-02")],
            resource_ids: vec![
                String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai'1"),
                String::from("/subscriptions/sub-02/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-2/deployments/gpt4o"),
            ],
            resource_types: vec![
                String::from("microsoft.cognitiveservices/accounts"),
                String::from("microsoft.cognitiveservices/accounts/deployments"),
            ],
            change_types: vec![String::from("Create"), String::from("Create")],
        };
        let sql = build_arg_unnest_upsert_sql(&batch, 1_760_000_000_000)
            .expect("valid batch should build UNNEST SQL");
        assert!(sql.contains("INSERT INTO shield_arg_resource_changes"));
        assert!(sql.contains("SELECT DISTINCT ON (sub_id, res_id, chg_type) sub_id,"), "{sql}");
        assert!(sql.contains("FROM UNNEST("));
        assert!(sql.contains("aoai''1"), "single quote must be SQL-escaped: {sql}");
        assert!(sql.contains("ON CONFLICT (subscription_id, resource_id, change_type, observed_at_ms)"));

        let bad = ArgUnnestUpsertBatch {
            batch_index: 1,
            subscription_ids: vec![String::from("sub-01")],
            resource_ids: vec![String::from("r1"), String::from("r2")],
            resource_types: vec![String::from("t1")],
            change_types: vec![String::from("Create")],
        };
        assert!(build_arg_unnest_upsert_sql(&bad, 1).is_err());
    }

    #[tokio::test]
    async fn persist_arg_unnest_skips_cleanly_when_dsn_unconfigured() {
        let batch = ArgUnnestUpsertBatch {
            batch_index: 0,
            subscription_ids: vec![String::from("sub-01")],
            resource_ids: vec![String::from("/subscriptions/sub-01/providers/Microsoft.CognitiveServices/accounts/a1")],
            resource_types: vec![String::from("microsoft.cognitiveservices/accounts")],
            change_types: vec![String::from("Create")],
        };
        let rec = persist_arg_unnest_batches_to_dsn(None, &[batch], 1_760_000_000_000).await;
        assert_eq!(rec.status, "skipped_unconfigured");
        assert_eq!(rec.rows_persisted, 0);
        assert!(rec.error.is_none());
    }

    #[test]
    fn scheduler_config_parses_40_subscriptions_and_20_uamis_and_defaults_off() {
        let empty = BTreeMap::<String, String>::new();
        assert!(ArgPoolSchedulerConfig::from_lookup(|k| empty.get(k).cloned()).is_none());

        let uamis = (1..=20)
            .map(|i| format!("11111111-1111-1111-1111-{i:012}"))
            .collect::<Vec<_>>()
            .join(",");
        let subs = (1..=40)
            .map(|i| format!("22222222-2222-2222-2222-{i:012}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut env = BTreeMap::new();
        env.insert(String::from("FDAI_ARG_POLL_INTERVAL_SECS"), String::from("15"));
        env.insert(
            String::from("FDAI_ARG_HUB_SUBSCRIPTION_ID"),
            String::from("00000000-0000-0000-0000-000000000001"),
        );
        env.insert(String::from("FDAI_ARG_UAMI_CLIENT_IDS"), uamis);
        env.insert(String::from("FDAI_ARG_TARGET_SUBSCRIPTIONS"), subs);
        env.insert(String::from("FDAI_ARG_ALLOWED_REGIONS"), String::from("koreacentral,eastus2"));

        let cfg = ArgPoolSchedulerConfig::from_lookup(|k| env.get(k).cloned())
            .expect("valid 20-UAMI 40-sub scheduler config should parse");
        assert!(!cfg.follow_monitored, "named targets stay fixed");
        assert_eq!(cfg.pool.identities.len(), 20);
        assert_eq!(cfg.pool.target_subscriptions.len(), 40);
        assert_eq!(cfg.pool.delta_poll_interval_secs, 15);
        assert_eq!(cfg.max_pages_per_worker, DEFAULT_ARG_POOL_MAX_PAGES_PER_WORKER);
        assert_eq!(cfg.allowed_regions, vec!["koreacentral", "eastus2"]);

        env.remove("FDAI_ARG_TARGET_SUBSCRIPTIONS");
        env.insert(
            String::from("FDAI_AZURE_SUBSCRIPTION_IDS"),
            String::from("22222222-2222-2222-2222-000000000001"),
        );
        let cfg = ArgPoolSchedulerConfig::from_lookup(|k| env.get(k).cloned()).expect("installer config should parse");
        assert!(cfg.follow_monitored, "without named targets the pool follows the monitored subscriptions");
    }
}
