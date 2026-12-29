//! Keyless Live Azure Monitor Log Analytics (`Heimdall`) & Activity Log (`Huginn`) Observer.
//!
//! Strictly read-only (`execution_authority = false`) background observer that queries:
//! 1. Azure Monitor Log Analytics (`https://api.loganalytics.io/v1/workspaces/{id}/query`)
//!    when `FDAI_MONITOR_WORKSPACE_ID` is configured -> updates `state_kv`
//!    (`observation-campaign:source:logs`) and records bounded 5-minute observation receipts.
//! 2. Azure Resource Manager Activity Log (`https://management.azure.com/subscriptions/{sub}/...`)
//!    when a subscription ID is configured -> updates `state_kv`
//!    (`observation-campaign:source:activity-log`) and records idempotent management events
//!    into `inventory_observation_journal` so `/operations/live` SSE reflects live activity.
//!
//! Never writes to hash-chained `audit_log` (preserves Saga integrity) and never fabricates
//! zero counts when credentials or upstreams are unavailable.

#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};

use fdai_http_runtime::serde::Serialize;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, KeylessAzureAdapter};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

mod activity_record;
mod change_actors;
pub(crate) mod lines;
mod metrics;
mod persistence;

use persistence::{persist_activity_outcome, persist_logs_outcome, persist_metrics_outcome};

pub const LOG_ANALYTICS_BASE_URL: &str = "https://api.loganalytics.io";
pub const LOG_ANALYTICS_SCOPE: &str = "https://api.loganalytics.io/";
pub const ARM_BASE_URL: &str = "https://management.azure.com";
pub const ARM_SCOPE: &str = "https://management.azure.com/";
pub const LOG_OBSERVER_SOURCE_IDENTITY: &str = "fdai.delivery.azure_log_observer";
pub const DEFAULT_LOG_OBSERVER_INTERVAL_SECS: u64 = 60;
const MIN_LOG_OBSERVER_INTERVAL_SECS: u64 = 30;
const MAX_LOG_OBSERVER_INTERVAL_SECS: u64 = 600;
const HTTP_TIMEOUT_SECS: u64 = 15;
const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const TOKEN_CACHE_TTL: Duration = Duration::from_secs(25 * 60);
const TOKEN_EXPIRY_SAFETY_MARGIN_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct LogObserverConfig {
    pub enabled: bool,
    pub database_url: Option<String>,
    pub workspace_id: Option<String>,
    pub subscription_id: Option<String>,
    pub subscription_ids: Vec<String>,
    pub interval_secs: u64,
}

impl LogObserverConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = fdai_contracts::runtime_settings::var("FDAI_LOG_OBSERVER_ENABLED")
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

        let workspace_id = fdai_contracts::runtime_settings::var("FDAI_MONITOR_WORKSPACE_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| is_valid_azure_guid_or_slug(s))
            .or_else(|| {
                fdai_contracts::runtime_settings::var("FDAI_MONITOR_WORKSPACE_IDS")
                    .ok()
                    .and_then(|raw| {
                        raw.split([',', ';', ' '])
                            .map(str::trim)
                            .find(|s| is_valid_azure_guid_or_slug(s))
                            .map(String::from)
                    })
            });

        let subscription_ids =
            crate::azure_log_observer_telemetry::parse_all_configured_subscriptions();
        let subscription_id = subscription_ids.first().cloned();

        let interval_secs = fdai_contracts::runtime_settings::var("FDAI_LOG_OBSERVER_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_LOG_OBSERVER_INTERVAL_SECS)
            .clamp(MIN_LOG_OBSERVER_INTERVAL_SECS, MAX_LOG_OBSERVER_INTERVAL_SECS);

        Self {
            enabled,
            database_url,
            workspace_id,
            subscription_id,
            subscription_ids,
            interval_secs,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LogObserverSnapshot {
    pub enabled: bool,
    pub running: bool,
    pub execution_authority: bool,
    pub workspace_configured: bool,
    pub subscription_configured: bool,
    pub interval_secs: u64,
    pub last_synced_at: Option<String>,
    pub logs_status: String,
    pub logs_rows_observed: u64,
    pub logs_errors_observed: u64,
    pub logs_duration_ms: Option<u64>,
    pub logs_error: Option<String>,
    pub activity_status: String,
    pub activity_events_observed: u64,
    pub activity_duration_ms: Option<u64>,
    pub activity_error: Option<String>,
    pub metrics_status: String,
    pub metrics_targets_probed: usize,
    pub metrics_points_collected: usize,
    pub metrics_duration_ms: Option<u64>,
    pub metrics_error: Option<String>,
    pub total_cycles: u64,
    pub threat_signature_hits: usize,
    pub threat_signature_catalog_rules: usize,
}

/// Keyless MI bearer token cache entry (shared with `mandatory_monitoring_observer` live lanes).
#[derive(Debug, Clone)]
pub(crate) struct CachedToken {
    token: String,
    expires_at: Instant,
}

#[derive(Clone)]
pub struct AzureLogObserverState {
    config: Arc<LogObserverConfig>,
    snapshot: Arc<RwLock<LogObserverSnapshot>>,
    in_flight: Arc<AtomicBool>,
    log_token_cache: Arc<RwLock<Option<CachedToken>>>,
    arm_token_cache: Arc<RwLock<Option<CachedToken>>>,
    anomaly_tx: tokio::sync::broadcast::Sender<Vec<crate::agent_runtime::ObservedAnomaly>>,
}

struct InFlightGuard<'a>(&'a AtomicBool);
impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl AzureLogObserverState {
    #[must_use]
    pub fn from_env() -> Self {
        let cfg = LogObserverConfig::from_env();
        let snap = LogObserverSnapshot {
            enabled: cfg.enabled
                && cfg.database_url.is_some()
                && (cfg.workspace_id.is_some() || cfg.subscription_id.is_some()),
            running: false,
            execution_authority: false,
            workspace_configured: cfg.workspace_id.is_some(),
            subscription_configured: cfg.subscription_id.is_some(),
            interval_secs: cfg.interval_secs,
            logs_status: if cfg.workspace_id.is_some() {
                String::from("pending")
            } else {
                String::from("unconfigured")
            },
            activity_status: if cfg.subscription_id.is_some() {
                String::from("pending")
            } else {
                String::from("unconfigured")
            },
            metrics_status: if cfg.subscription_id.is_some() {
                String::from("pending")
            } else {
                String::from("unconfigured")
            },
            threat_signature_catalog_rules:
                fdai_domain_core::subscription_security_shield::total_threat_rule_count(),
            ..LogObserverSnapshot::default()
        };
        Self {
            config: Arc::new(cfg),
            snapshot: Arc::new(RwLock::new(snap)),
            in_flight: Arc::new(AtomicBool::new(false)),
            log_token_cache: Arc::new(RwLock::new(None)),
            arm_token_cache: Arc::new(RwLock::new(None)),
            anomaly_tx: tokio::sync::broadcast::channel(256).0,
        }
    }
    pub fn subscribe_anomalies(&self) -> tokio::sync::broadcast::Receiver<Vec<crate::agent_runtime::ObservedAnomaly>> {
        self.anomaly_tx.subscribe()
    }

    pub fn spawn_background_loop(&self) {
        if !self.config.enabled
            || self.config.database_url.is_none()
            || (self.config.workspace_id.is_none() && self.config.subscription_id.is_none())
        {
            return;
        }
        let state = self.clone();
        let interval = Duration::from_secs(self.config.interval_secs);
        crate::keep_running::keep_running("azure-log-observer", move || {
            let state = state.clone();
            async move {
            // Brief startup stagger so inventory observer acquires initial token first.
            tokio::time::sleep(Duration::from_secs(3)).await;
            loop {
                let snap = state.run_cycle_once().await;
                if snap.logs_error.is_some() || snap.activity_error.is_some() || snap.metrics_error.is_some() {
                    eprintln!(
                        "[azure-log-observer] cycle={} logs={} (rows={}, errs={}, err={:?}) activity={} (events={}, err={:?}) metrics={} (targets={}, pts={}, err={:?})",
                        snap.total_cycles,
                        snap.logs_status,
                        snap.logs_rows_observed,
                        snap.logs_errors_observed,
                        snap.logs_error,
                        snap.activity_status,
                        snap.activity_events_observed,
                        snap.activity_error,
                        snap.metrics_status,
                        snap.metrics_targets_probed,
                        snap.metrics_points_collected,
                        snap.metrics_error,
                    );
                } else {
                    eprintln!(
                        "[azure-log-observer] cycle={} logs=ok (rows={}, errs={}, {}ms) activity=ok (events={}, {}ms) metrics=ok (targets={}, pts={}, {}ms)",
                        snap.total_cycles,
                        snap.logs_rows_observed,
                        snap.logs_errors_observed,
                        snap.logs_duration_ms.unwrap_or(0),
                        snap.activity_events_observed,
                        snap.activity_duration_ms.unwrap_or(0),
                        snap.metrics_targets_probed,
                        snap.metrics_points_collected,
                        snap.metrics_duration_ms.unwrap_or(0),
                    );
                }
                tokio::time::sleep(interval).await;
            }
        }
        });
    }

    pub(crate) async fn acquire_cached_token(
        cache: &RwLock<Option<CachedToken>>,
        scope: &str,
        force_refresh: bool,
    ) -> Result<String, String> {
        if force_refresh {
            *cache.write().await = None;
        } else if let Some(cached) = cache.read().await.as_ref() {
            if Instant::now() < cached.expires_at {
                return Ok(cached.token.clone());
            }
        }
        let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
        let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
        let token = adapter
            .acquire_bearer_token(scope, imds_override.as_deref())
            .await?;
        let ttl = compute_token_cache_ttl(&token, current_unix_secs());
        if !ttl.is_zero() {
            *cache.write().await = Some(CachedToken {
                token: token.clone(),
                expires_at: Instant::now() + ttl,
            });
        }
        Ok(token)
    }

    pub async fn run_cycle_once(&self) -> LogObserverSnapshot {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return self.snapshot.read().await.clone();
        }
        let _guard = InFlightGuard(&self.in_flight);
        {
            let mut s = self.snapshot.write().await;
            s.running = true;
        }

        let Some(dsn) = self.config.database_url.as_deref() else {
            let mut s = self.snapshot.write().await;
            s.running = false;
            return s.clone();
        };

        let now_iso = format_utc_rfc3339_now();
        let (logs_outcome, activity_outcome, metrics_outcome) = tokio::join!(
            self.probe_log_analytics(dsn),
            self.probe_activity_log(dsn),
            self.probe_azure_metrics(dsn),
        );

        if let Some(ref ao) = activity_outcome {
            if !ao.events.is_empty() {
                let candidates: Vec<crate::azure_log_observer_telemetry::ActivityAlertCandidate<'_>> =
                    ao.events
                        .iter()
                        .filter(|ev| ev.raises_alerts())
                        .map(|ev| crate::azure_log_observer_telemetry::ActivityAlertCandidate {
                            event_id: ev.event_id.as_str(),
                            operation: ev.operation.as_str(),
                            operation_status: ev.operation_status.as_str(),
                            resource_id: ev.resource_id.as_str(),
                            resource_type: ev.resource_type.as_str(),
                            scope_ref: ev.scope_ref.as_str(),
                            level: ev.level.as_str(),
                            caller: ev.caller.as_str(),
                            caller_ip: ev.caller_ip.as_str(),
                            user_agent: ev.user_agent.as_str(),
                        })
                        .collect();
                let alerts = crate::azure_log_observer_telemetry::build_admin_alerts_from_activity_candidates(&candidates);
                if !alerts.is_empty() {
                    let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&alerts);
                }
            }
        }

        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::checkout_pooled(&pg_cfg).await {
                if let Some(ref lo) = logs_outcome {
                    let _ = persist_logs_outcome(&mut client, lo, &now_iso).await;
                }
                if let Some(ref ao) = activity_outcome {
                    let _ = persist_activity_outcome(&mut client, ao, &now_iso).await;
                    if let Err(err) = change_actors::name_change_actors(&mut client, &ao.events).await {
                        eprintln!("[azure-log-observer] {err}");
                    }
                }
                if let Some(ref mo) = metrics_outcome {
                    if let Ok(critical) = persist_metrics_outcome(&mut client, mo, &now_iso).await {
                        if !critical.is_empty() {
                            let _ = self.anomaly_tx.send(critical);
                        }
                    }
                }
                PgWireClient::checkin_pooled(&pg_cfg, client).await;
            }
        }

        let mut s = self.snapshot.write().await;
        s.running = false;
        s.last_synced_at = Some(now_iso);
        s.total_cycles += 1;
        if let Some(lo) = logs_outcome {
            s.logs_status = lo.status;
            s.logs_rows_observed = lo.total_rows;
            s.logs_errors_observed = lo.error_rows;
            s.logs_duration_ms = Some(lo.duration_ms);
            s.logs_error = lo.error;
        }
        if let Some(ao) = activity_outcome {
            s.activity_status = ao.status;
            s.activity_events_observed = ao.events.len() as u64;
            s.threat_signature_hits = ao
                .events
                .iter()
                .map(|e| e.threat_hits().len())
                .sum();
            s.threat_signature_catalog_rules =
                fdai_domain_core::subscription_security_shield::total_threat_rule_count();
            s.activity_duration_ms = Some(ao.duration_ms);
            s.activity_error = ao.error;
        }
        if let Some(mo) = metrics_outcome {
            s.metrics_status = mo.status;
            s.metrics_targets_probed = mo.targets_probed;
            s.metrics_points_collected = mo.points_collected;
            s.metrics_duration_ms = Some(mo.duration_ms);
            s.metrics_error = mo.error;
        }
        s.clone()
    }

    async fn store_scoped_log_errors(
        &self,
        dsn: &str,
        scoped: &crate::azure_log_observer_telemetry::ScopedLogErrors,
    ) {
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else { return };
        let Ok(mut client) = PgWireClient::checkout_pooled(&pg_cfg).await else { return };
        let raised = crate::azure_log_observer_telemetry::persist_scoped_log_errors(
            &mut client, scoped, &five_minute_slot_iso(), &format_utc_rfc3339_now(),
        )
        .await;
        if !raised.is_empty() {
            let _ = self.anomaly_tx.send(raised);
        }
        PgWireClient::checkin_pooled(&pg_cfg, client).await;
    }

    async fn probe_log_analytics(&self, dsn: &str) -> Option<LogAnalyticsOutcome> {
        let discovery = match PgConnectionConfig::from_dsn(dsn) {
            Ok(cfg) => discover_approved_log_workspaces_with_pg(&cfg, self.config.workspace_id.as_deref()).await,
            Err(_) => crate::azure_log_observer_telemetry::WorkspaceDiscoveryReport::default(),
        };
        let workspaces = discovery.queryable;
        let skipped_private_only = discovery.skipped_private_only_count;
        if workspaces.is_empty() {
            // The last workspace can be gone while one of its alerts is open.
            if discovery.approved.is_some() {
                let nothing_read = crate::azure_log_observer_telemetry::ScopedLogErrors {
                    incomplete: skipped_private_only,
                    approved: discovery.approved,
                    ..Default::default()
                };
                self.store_scoped_log_errors(dsn, &nothing_read).await;
            }
            return (skipped_private_only > 0).then(|| LogAnalyticsOutcome {
                workspace_id: String::from("private-only-workspaces"),
                status: String::from("degraded"),
                coverage: String::from("private_link_required"),
                freshness: String::from("unavailable"),
                duration_ms: 0, total_rows: 0, error_rows: 0, tables: Vec::new(),
                error: Some(format!("log_analytics_public_query_disabled: {skipped_private_only} workspace(s) require AMPLS/private network mode")),
            });
        }
        let primary_ws = workspaces[0].clone();
        let started = Instant::now();
        let token = match Self::acquire_cached_token(&self.log_token_cache, LOG_ANALYTICS_SCOPE, false).await {
            Ok(t) => t,
            Err(err) => {
                return Some(LogAnalyticsOutcome {
                    workspace_id: primary_ws,
                    status: String::from("degraded"),
                    coverage: String::from("unreachable"),
                    freshness: String::from("unavailable"),
                    duration_ms: started.elapsed().as_millis() as u64,
                    total_rows: 0,
                    error_rows: 0,
                    tables: Vec::new(),
                    error: Some(format!("log analytics token error: {err}")),
                });
            }
        };

        let kql = crate::azure_log_observer_telemetry::build_log_analytics_summary_kql();
        let body = json!({
            "query": kql,
            "timespan": "PT30M"
        })
        .to_string();

        let mut total_rows = 0u64;
        let mut error_rows = 0u64;
        let mut merged_tables: std::collections::BTreeMap<String, (u64, u64)> =
            std::collections::BTreeMap::new();
        let mut any_succeeded = false;
        let mut any_partial = false;
        let mut first_err: Option<String> = None;

        struct WsProbeOutcome {
            ok: bool,
            partial: bool,
            isolated: bool,
            rows: u64,
            errs: u64,
            tbls: Vec<(String, u64, u64)>,
            scoped: crate::azure_log_observer_telemetry::ScopedLogErrors,
            err_opt: Option<String>,
        }
        let now_secs = crate::azure_log_observer_telemetry::current_unix_secs_now();
        let mut isolated_count = 0usize;
        // Azure runs five queries of one identity at a time. With all five taken, the question of an operator waited until it gave up.
        let ws_sem = Arc::new(tokio::sync::Semaphore::new(3));
        let ws_futs = workspaces.iter().cloned().map(|ws_id| {
            let sem_c = Arc::clone(&ws_sem);
            let tok = token.clone();
            let body_c = body.clone();
            let dsn_c = dsn.to_string();
            let log_cache = Arc::clone(&self.log_token_cache);
            let sub_cfg = self.config.subscription_id.clone();
            async move {
                if let Some(reason) = crate::azure_log_observer_telemetry::is_workspace_circuit_open(&ws_id, now_secs) {
                    return WsProbeOutcome {
                        ok: false,
                        partial: false,
                        isolated: true,
                        rows: 0,
                        errs: 0,
                        tbls: Vec::new(),
                        scoped: Default::default(),
                        err_opt: Some(format!("workspace_circuit_isolated({ws_id}): {reason}")),
                    };
                }
                let _permit = sem_c.acquire_owned().await;
                let url = format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/{ws_id}/query");
                let mut active_tok = tok;
                let mut resp = http_json_request(Method::POST, &url, &active_tok, Some(body_c.clone())).await;
                if let Err(ref err) = resp {
                    if is_auth_token_error(err) {
                        if let Ok(refreshed) =
                            Self::acquire_cached_token(&log_cache, LOG_ANALYTICS_SCOPE, true).await
                        {
                            active_tok = refreshed;
                            resp = http_json_request(Method::POST, &url, &active_tok, Some(body_c)).await;
                        }
                    }
                }
                match resp {
                    Ok(val) => {
                        crate::azure_log_observer_telemetry::clear_workspace_circuit(&ws_id);
                        let health = fdai_domain_core::telemetry_governance::parse_log_analytics_response_health(&val);
                        let partial = health.has_partial_error || health.truncated;
                        let part_err = if partial { health.error_message.or(health.error_code) } else { None };
                        let (rows, errs, tbls) = parse_log_analytics_summary(&val);
                        let has_guest_rows = tbls.iter().any(|(k, _, _)| matches!(k.as_str(), "Syslog" | "Event" | "Heartbeat" | "Perf" | "ConfigurationData"));
                        if has_guest_rows {
                            let gpu_body = crate::gpu_driver_telemetry_sync::build_log_analytics_gpu_driver_request_body();
                            if let Ok(gpu_val) = http_json_request(Method::POST, &url, &active_tok, Some(gpu_body)).await {
                                let _ = crate::gpu_driver_telemetry_sync::extract_and_persist_log_analytics_gpu_drivers(&dsn_c, &gpu_val, &format_utc_rfc3339_now()).await;
                            }
                        }
                        let ws_ref = crate::azure_log_observer_telemetry::workspace_ref(&ws_id);
                        let mut scoped = crate::azure_log_observer_telemetry::ScopedLogErrors::default();
                        let mut read_all = rows == 0 && !partial;
                        if rows > 0 {
                            let scoped_body = json!({
                                "query": crate::azure_log_observer_telemetry::build_resource_scoped_log_error_kql(),
                                "timespan": "PT30M"
                            }).to_string();
                            if let Ok(scoped_val) = http_json_request(Method::POST, &url, &active_tok, Some(scoped_body)).await {
                                let (scoped_rows, complete) = crate::azure_log_observer_telemetry::parse_resource_scoped_log_errors(&scoped_val);
                                read_all = complete;
                                let fallback_scope = sub_cfg
                                    .as_deref()
                                    .map(|s| format!("scope-{}", &sha256_hex(s.as_bytes())[..16]))
                                    .unwrap_or_else(|| format!("scope-log-{ws_ref}"));
                                for (rid, tname, tot, e_cnt) in scoped_rows {
                                    let neutral_rid = crate::azure_inventory_observer::to_neutral_id(&rid);
                                    let (eff_scope, eff_rid) = if neutral_rid.starts_with("scope-") {
                                        (neutral_rid.split('/').next().unwrap_or(&fallback_scope).to_string(), neutral_rid)
                                    } else {
                                        (fallback_scope.clone(), neutralize_arm_resource_id(&rid, &fallback_scope))
                                    };
                                    scoped.add(eff_scope, eff_rid, tname, tot, e_cnt, &ws_ref);
                                }
                            }
                        }
                        if read_all {
                            scoped.complete.insert(ws_ref);
                        }
                        WsProbeOutcome { ok: true, partial, isolated: false, rows, errs, tbls, scoped, err_opt: part_err }
                    }
                    Err(err) => {
                        let isolated = if crate::azure_log_observer_telemetry::is_permanent_workspace_error(&err) {
                            crate::azure_log_observer_telemetry::trip_workspace_circuit(&ws_id, now_secs, &err);
                            true
                        } else {
                            false
                        };
                        WsProbeOutcome { ok: false, partial: !isolated, isolated, rows: 0, errs: 0, tbls: Vec::new(), scoped: Default::default(), err_opt: Some(err) }
                    }
                }
            }
        });
        let mut scoped = crate::azure_log_observer_telemetry::ScopedLogErrors {
            incomplete: skipped_private_only,
            approved: discovery.approved,
            ..Default::default()
        };
        for item in futures_util::future::join_all(ws_futs).await {
            scoped.incomplete += usize::from(item.scoped.complete.is_empty());
            scoped.complete.extend(item.scoped.complete);
            for ((scope, resource, table), count) in item.scoped.counts {
                scoped.add(scope, resource, table, count.total, count.errors, &count.workspace);
            }
            if item.ok { any_succeeded = true; }
            if item.partial { any_partial = true; }
            if item.isolated { isolated_count += 1; }
            total_rows = total_rows.saturating_add(item.rows);
            error_rows = error_rows.saturating_add(item.errs);
            for (tname, trows, terrs) in item.tbls {
                let entry = merged_tables.entry(tname).or_insert((0, 0));
                entry.0 = entry.0.saturating_add(trows);
                entry.1 = entry.1.saturating_add(terrs);
            }
            if first_err.is_none() && item.err_opt.is_some() {
                first_err = item.err_opt;
            }
        }

        if any_succeeded {
            self.store_scoped_log_errors(dsn, &scoped).await;
        }

        let duration_ms = started.elapsed().as_millis() as u64;
        let mut tables: Vec<(String, u64, u64)> = merged_tables
            .into_iter()
            .map(|(k, (r, e))| (k, r, e))
            .collect();
        tables.sort_by(|a, b| b.1.cmp(&a.1));

        if any_succeeded {
            let effective_partial = any_partial || skipped_private_only > 0;
            let (status, coverage) = if effective_partial { ("partial", "partial") } else { ("healthy", "ready") };
            let err_msg = if any_partial { first_err } else if skipped_private_only > 0 { Some(format!("log_analytics_public_query_disabled: {skipped_private_only} private-only workspace(s) skipped in public mode")) } else { None };
            Some(LogAnalyticsOutcome {
                workspace_id: primary_ws,
                status: String::from(status),
                coverage: String::from(coverage),
                freshness: String::from("fresh"),
                duration_ms,
                total_rows,
                error_rows,
                tables,
                error: err_msg,
            })
        } else {
            let is_priv = first_err.as_deref().is_some_and(crate::azure_log_observer_telemetry::is_private_link_or_network_blocked_error);
            let cov = if is_priv { "private_link_required" } else if isolated_count >= workspaces.len() { "isolated" } else { "unreachable" };
            Some(LogAnalyticsOutcome {
                workspace_id: primary_ws,
                status: String::from("degraded"),
                coverage: String::from(cov),
                freshness: String::from("unavailable"),
                duration_ms,
                total_rows: 0,
                error_rows: 0,
                tables: Vec::new(),
                error: first_err.or_else(|| Some(String::from("log_analytics_probe_failed"))),
            })
        }
    }

    async fn probe_activity_log(&self, dsn: &str) -> Option<ActivityLogOutcome> {
        let mut sub_ids = load_saved_scope_subscriptions_from_pg(dsn).await;
        let mut seen: std::collections::BTreeSet<String> = sub_ids
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        for env_sub in crate::azure_log_observer_telemetry::parse_all_configured_subscriptions() {
            if seen.insert(env_sub.to_ascii_lowercase()) {
                sub_ids.push(env_sub);
            }
        }
        if sub_ids.is_empty() {
            if let Some(primary) = self.config.subscription_id.as_deref() {
                sub_ids.push(primary.to_string());
            } else {
                return None;
            }
        }
        let primary_sub = sub_ids[0].clone();
        let started = Instant::now();
        let token = match Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, false).await {
            Ok(t) => t,
            Err(err) => {
                return Some(ActivityLogOutcome {
                    subscription_id: primary_sub,
                    status: String::from("degraded"),
                    coverage: String::from("unreachable"),
                    freshness: String::from("unavailable"),
                    duration_ms: started.elapsed().as_millis() as u64,
                    events: Vec::new(),
                    error: Some(format!("arm token error: {err}")),
                });
            }
        };

        let since_iso = format_utc_rfc3339_offset_secs(-1800);
        let mut all_events: Vec<ActivityLogEventItem> = Vec::new();
        let active_tok = token;
        let mut any_ok = false;
        let mut first_err: Option<String> = None;
        let active_subs: Vec<String> = sub_ids
            .iter()
            .take(crate::azure_log_observer_telemetry::MAX_ACTIVITY_LOG_SUBSCRIPTIONS)
            .cloned()
            .collect();
        let saved_rg_map = Arc::new(
            crate::azure_log_observer_telemetry::load_saved_scope_rg_map_from_pg(dsn).await,
        );
        let run_pass = |tok_in: &str| {
            let sem = Arc::new(tokio::sync::Semaphore::new(
                crate::azure_log_observer_telemetry::MAX_ACTIVITY_LOG_SUB_CONCURRENCY,
            ));
            let futs = active_subs.iter().cloned().map(|sub_id| {
                let sem_c = Arc::clone(&sem);
                let tok = tok_in.to_string();
                let since = since_iso.clone();
                let rg_map_c = Arc::clone(&saved_rg_map);
                async move {
                    let _permit = sem_c.acquire_owned().await;
                    let rg_scopes = match parse_authorized_rg_scopes_for_subscription(&sub_id) {
                        Ok(Some(scopes)) => Some(scopes),
                        Ok(None) => rg_map_c.get(&sub_id.to_ascii_lowercase()).cloned(),
                        Err(err) => return (false, Vec::new(), Some(err)),
                    };
                    let judged = crate::mandatory_monitoring_observer::controls_judge_subscription(&sub_id);
                    let mut sub_events = Vec::new();
                    let mut sub_ok = false;
                    let mut sub_err: Option<String> = None;
                    for batch in crate::azure_log_observer_telemetry::build_activity_log_rg_batches(rg_scopes.as_deref()) {
                        let filter = match batch {
                            Some(rgs) if rgs.len() == 1 => format!("eventTimestamp ge '{since}' and resourceGroupName eq '{}'", rgs[0]),
                            Some(rgs) => format!("eventTimestamp ge '{since}' and ({})", rgs.iter().map(|rg| format!("resourceGroupName eq '{rg}'")).collect::<Vec<_>>().join(" or ")),
                            None => format!("eventTimestamp ge '{since}'"),
                        };
                        let mut next_url = Some(format!("{ARM_BASE_URL}/subscriptions/{sub_id}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter={}&$top=100", encode_odata_query_value(&filter)));
                        let mut page = 0usize;
                        while let Some(url) = next_url.take() {
                            if page >= crate::azure_log_observer_telemetry::MAX_ACTIVITY_LOG_PAGES { break; }
                            page += 1;
                            match http_json_request(Method::GET, &url, &tok, None).await {
                                Ok(val) => { sub_ok = true; sub_events.extend(parse_activity_log_events(&val, &sub_id, judged)); next_url = crate::azure_log_observer_telemetry::extract_safe_arm_next_link(&val, ARM_BASE_URL); }
                                Err(err) => { if sub_err.is_none() { sub_err = Some(err); } }
                            }
                        }
                    }
                    (sub_ok, sub_events, sub_err)
                }
            });
            futures_util::future::join_all(futs)
        };
        let mut results = run_pass(&active_tok).await;
        if !results.is_empty() && results.iter().all(|(ok, _, e)| !ok && e.as_deref().is_some_and(is_auth_token_error)) {
            if let Ok(refreshed) = Self::acquire_cached_token(&self.arm_token_cache, ARM_SCOPE, true).await {
                results = run_pass(&refreshed).await;
            }
        }
        for (sub_ok, sub_events, sub_err) in results {
            if sub_ok { any_ok = true; }
            all_events.extend(sub_events);
            if first_err.is_none() && sub_err.is_some() { first_err = sub_err; }
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        if any_ok {
            Some(ActivityLogOutcome {
                subscription_id: primary_sub,
                status: String::from(if first_err.is_some() { "partial" } else { "healthy" }),
                coverage: String::from(if first_err.is_some() { "partial" } else { "ready" }),
                freshness: String::from("fresh"),
                duration_ms,
                events: all_events,
                error: first_err,
            })
        } else {
            Some(ActivityLogOutcome {
                subscription_id: primary_sub,
                status: String::from("degraded"),
                coverage: String::from("unreachable"),
                freshness: String::from("unavailable"),
                duration_ms,
                events: Vec::new(),
                error: first_err,
            })
        }
    }
}

#[derive(Debug, Clone)]
struct LogAnalyticsOutcome {
    workspace_id: String,
    status: String,
    coverage: String,
    freshness: String,
    duration_ms: u64,
    total_rows: u64,
    error_rows: u64,
    tables: Vec<(String, u64, u64)>,
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct ActivityLogEventItem {
    event_id: String,
    /// The same for the start, the acceptance, and the result of one operation.
    correlation_id: String,
    operation: String,
    operation_status: String,
    /// A mandatory control judges this event with its request, so its name alone raises nothing.
    judged_by_control: bool,
    /// Such as `Administrative`, `ServiceHealth` or `Policy`. Empty when the event does not name it.
    category: String,
    resource_id: String,
    resource_type: String,
    scope_ref: String,
    timestamp: String,
    level: String,
    caller: String,
    /// The managed identity behind the caller, when the token names it.
    caller_name: String,
    caller_ip: String,
    user_agent: String,
}

impl ActivityLogEventItem {
    /// `false` for a record that changed nothing and for an act that a mandatory control reports.
    fn raises_alerts(&self) -> bool {
        use fdai_domain_core::subscription_security_shield::mandatory_monitoring::activity_took_effect;
        activity_took_effect(&self.operation_status) && !self.judged_by_control
    }

    fn threat_hits(&self) -> Vec<fdai_domain_core::subscription_security_shield::ThreatRuleMatch> {
        if !self.raises_alerts() {
            return Vec::new();
        }
        fdai_domain_core::subscription_security_shield::evaluate_threat_text(
            fdai_domain_core::subscription_security_shield::ThreatSurface::Any,
            &format!("{} {} {} {}", self.operation, self.resource_type, self.operation_status, self.level),
        )
    }
}

#[derive(Debug, Clone)]
struct ActivityLogOutcome {
    subscription_id: String,
    status: String,
    coverage: String,
    freshness: String,
    duration_ms: u64,
    events: Vec<ActivityLogEventItem>,
    error: Option<String>,
}

pub fn build_log_observer_routes(state: AzureLogObserverState) -> Router {
    Router::new()
        .route("/internal/log/observer/status", get(handle_log_status))
        .route("/internal/log/observer/sync", post(handle_log_sync))
        .route("/internal/log/lines", post(lines::handle_log_lines))
        .with_state(state)
}

/// Compute Higher-Order Thought (HOT) coverage, freshness, and lineage health for the
/// Azure Log/Activity/Metrics Observer (`Heimdall`, `execution_authority = false`).
#[must_use]
pub fn compute_log_observer_hot_health(
    snap: &LogObserverSnapshot,
    now_epoch_secs: i64,
) -> fdai_domain_core::higher_order_monitor::HotObserverHealthContract {
    let poll_secs = snap.interval_secs.max(30) as f64;
    let elapsed_secs = (snap.total_cycles as f64) * poll_secs;
    let healthy_subsystems = [
        snap.logs_status.as_str(),
        snap.activity_status.as_str(),
        snap.metrics_status.as_str(),
    ]
    .iter()
    .filter(|s| {
        s.eq_ignore_ascii_case("healthy")
            || s.eq_ignore_ascii_case("ok")
            || s.eq_ignore_ascii_case("unconfigured")
    })
    .count() as f64;
    let covered_secs = if elapsed_secs > 0.0 {
        elapsed_secs * (healthy_subsystems / 3.0)
    } else {
        0.0
    };
    let has_error = snap.logs_error.is_some()
        || snap.activity_error.is_some()
        || snap.metrics_error.is_some();
    let last_age_secs = snap.last_synced_at.as_deref().and_then(|ts| {
        fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(ts)
            .map(|synced| (now_epoch_secs - synced) as f64)
    });
    let unique_events = snap
        .logs_rows_observed
        .saturating_add(snap.activity_events_observed)
        .saturating_add(snap.metrics_points_collected as u64);
    fdai_domain_core::higher_order_monitor::evaluate_observer_hot_health(
        "azure-log-observer",
        elapsed_secs,
        covered_secs,
        last_age_secs,
        poll_secs,
        has_error,
        unique_events,
        1,
        !snap.execution_authority,
        !snap.enabled,
    )
}

async fn handle_log_status(State(state): State<AzureLogObserverState>) -> impl IntoResponse {
    let snap = state.snapshot.read().await.clone();
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let hot_health = compute_log_observer_hot_health(&snap, now_secs);
    let mut payload = serde_json::to_value(&snap).unwrap_or_else(|_| json!({}));
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            String::from("hot_health"),
            serde_json::to_value(&hot_health).unwrap_or_else(|_| json!({})),
        );
    }
    fdai_http_runtime::json_no_store(StatusCode::OK, payload)
}

async fn handle_log_sync(
    State(state): State<AzureLogObserverState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let snap = state.run_cycle_once().await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({ "ok": true, "snapshot": snap }),
    )
}

fn is_valid_azure_guid_or_slug(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn is_auth_token_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.starts_with("http 401:")
        || low.contains("expiredauthenticationtoken")
        || low.contains("invalidtokenerror")
        || (low.starts_with("http 403:") && low.contains("authentication"))
}

use crate::azure_log_observer_telemetry::{parse_jwt_exp_unix_secs, parse_log_analytics_summary};

fn compute_token_cache_ttl(token: &str, now_unix_secs: u64) -> Duration {
    match parse_jwt_exp_unix_secs(token) {
        Some(exp) => {
            let safe_until = exp.saturating_sub(TOKEN_EXPIRY_SAFETY_MARGIN_SECS);
            if safe_until <= now_unix_secs {
                Duration::ZERO
            } else {
                Duration::from_secs((safe_until - now_unix_secs).min(TOKEN_CACHE_TTL.as_secs()))
            }
        }
        None => TOKEN_CACHE_TTL,
    }
}

fn is_allowed_azure_url(url: &str) -> bool {
    url.starts_with("https://api.loganalytics.io/")
        || url.starts_with("https://management.azure.com/")
}

/// Log Analytics wraps what is wrong with a query in several errors that only say "invalid".
fn innermost_message(body: &[u8]) -> Option<String> {
    let answer: Value = serde_json::from_slice(body).ok()?;
    let mut error = answer["error"].get("innererror")?;
    while let Some(inner) = error.get("innererror") {
        error = inner;
    }
    let (code, message) = (error["code"].as_str().unwrap_or(""), error["message"].as_str()?);
    Some(format!("{code} {message}").trim().to_string())
}

pub(crate) async fn http_json_request(
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<String>,
) -> Result<Value, String> {
    if !is_allowed_azure_url(url) {
        return Err(format!("blocked non-allowlisted url: {url}"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let payload = body.map(Bytes::from).unwrap_or_default();
    let has_body = !payload.is_empty();
    for attempt in 0..crate::azure_log_observer_telemetry::MAX_AZURE_HTTP_ATTEMPTS {
        let mut req_builder = Request::builder()
            .method(method.clone())
            .uri(url)
            .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
            .header(header::ACCEPT, "application/json");
        if has_body {
            req_builder = req_builder.header(header::CONTENT_TYPE, "application/json");
        }
        if url.starts_with(LOG_ANALYTICS_BASE_URL) {
            // Without it Azure keeps a query that nobody waits for any more, and it blocks the next ones.
            req_builder = req_builder.header("Prefer", format!("wait={HTTP_TIMEOUT_SECS}"));
        }
        let req = req_builder
            .body(Full::new(payload.clone()))
            .map_err(|e| format!("request build error: {e}"))?;

        let resp = tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), client.request(req))
            .await
            .map_err(|_| String::from("http request timed out"))?
            .map_err(|e| format!("http transport error: {e}"))?;
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let quota_reset = resp
            .headers()
            .get("x-ms-user-quota-resets-after")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let bytes = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES)
            .collect()
            .await
            .map_err(|e| format!("body read error: {e}"))?
            .to_bytes();
        if status.is_success() {
            return serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("json parse error: {e}"));
        }
        if crate::azure_log_observer_telemetry::is_retryable_azure_status(status.as_u16())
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
        let preview = innermost_message(&bytes).unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
        let short: String = preview.chars().take(240).collect();
        return Err(format!("http {}: {short}", status.as_u16()));
    }
    Err(String::from("http retry exhausted"))
}

fn encode_odata_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Parse `FDAI_AZURE_RESOURCE_GROUP_SCOPES` supporting both `rg-name` and `sub-id/rg-name`.
/// Fails closed on ANY malformed token (even when mixed with valid tokens) or unmatched subscription.
pub(crate) fn parse_authorized_rg_scopes_for_subscription(sub_id: &str) -> Result<Option<Vec<String>>, String> {
    let Ok(raw) = std::env::var("FDAI_AZURE_RESOURCE_GROUP_SCOPES") else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut rgs = Vec::new();
    for entry in trimmed.split([',', ';']) {
        let tok = entry.trim();
        if tok.is_empty() {
            continue;
        }
        let rg_part = if let Some((sub_part, rg)) = tok.split_once('/') {
            let clean_sub = sub_part.trim();
            if clean_sub.is_empty() || rg.contains('/') {
                return Err(String::from("invalid_rg_scope_token_fail_closed"));
            }
            if !clean_sub.eq_ignore_ascii_case(sub_id.trim()) {
                continue;
            }
            rg.trim()
        } else {
            tok
        };
        if rg_part.is_empty()
            || !rg_part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(String::from("invalid_rg_scope_token_fail_closed"));
        }
        rgs.push(rg_part.to_string());
    }
    if rgs.is_empty() {
        Err(String::from(
            "invalid_or_unmatched_rg_scope_config_fail_closed",
        ))
    } else {
        Ok(Some(rgs))
    }
}

/// Discover approved Log Analytics workspace IDs (`customerId`) inside `AuthorizedScopeEnvelope`,
/// skipping any workspace suppressed by `evaluate_permission_suppression` with policy/etag/backend checks.
/// Also reused by `mandatory_monitoring_observer` (multi-workspace read-in-place).
pub(crate) async fn discover_approved_log_workspaces_with_pg(
    pg_cfg: &PgConnectionConfig,
    default_ws: Option<&str>,
) -> crate::azure_log_observer_telemetry::WorkspaceDiscoveryReport {
    use fdai_domain_core::telemetry_governance::{
        evaluate_permission_suppression, DenialDisposition, PermissionDecisionRecord,
        PermissionSuppressionOutcome, ScopeMembership, TelemetryBackendKind,
    };
    use crate::azure_log_observer_telemetry::WorkspaceDiscoveryReport;

    let gw_cfg = crate::telemetry_gateway::TelemetryGatewayConfig::from_env();
    let mut envelope = gw_cfg.envelope.clone();
    let Ok(mut client) = PgWireClient::checkout_pooled(pg_cfg).await else { return WorkspaceDiscoveryReport::default(); };
    if let Ok(scope_q) = client
        .simple_query(
            "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
        )
        .await
    {
        if let Some(raw) = scope_q
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
        {
            for sub in crate::azure_inventory_observer::parse_saved_azure_scope_subscription_ids(raw) {
                envelope
                    .approved_subscriptions
                    .insert(sub.to_ascii_lowercase());
            }
        }
    }

    let now_secs = current_unix_secs() as i64;
    let mut denied_scopes = std::collections::BTreeSet::new();
    let denied_sql = format!(
        "SELECT LOWER(scope_arm_id), permission_fingerprint, disposition, COALESCE(downgraded_mode, ''), \
                policy_revision, role_assignment_etag, COALESCE(incident_id, ''), \
                COALESCE(EXTRACT(EPOCH FROM expires_at)::bigint, 0) \
         FROM telemetry_permission_decision_ledger \
         WHERE LOWER(tenant_id) = LOWER({}) \
           AND LOWER(target_backend) = LOWER({})",
        pg_quote_literal(&envelope.tenant_id),
        pg_quote_literal(TelemetryBackendKind::AzureLogAnalytics.as_str()),
    );
    match client.simple_query(&denied_sql).await {
        Ok(res) => {
            for row in &res.rows {
                let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
                let scope = g(0).trim().to_ascii_lowercase();
                let Some(disp) = DenialDisposition::parse_disposition(g(2)) else {
                    continue;
                };
                let downgraded = g(3).trim();
                let inc = g(6).trim();
                let exp_raw: i64 = g(7).parse().unwrap_or(0);
                let rec = PermissionDecisionRecord {
                    permission_fingerprint: g(1).to_string(),
                    disposition: disp,
                    downgraded_mode: if downgraded.is_empty() {
                        None
                    } else {
                        Some(downgraded.to_string())
                    },
                    policy_revision: g(4).to_string(),
                    role_assignment_etag: g(5).to_string(),
                    incident_id: if inc.is_empty() {
                        None
                    } else {
                        Some(inc.to_string())
                    },
                    expires_at_epoch_secs: if exp_raw > 0 { Some(exp_raw) } else { None },
                };
                let outcome = evaluate_permission_suppression(
                    &rec,
                    now_secs,
                    &gw_cfg.policy_revision,
                    &gw_cfg.role_assignment_etag,
                    None,
                );
                if matches!(
                    outcome,
                    PermissionSuppressionOutcome::SuppressPermanent
                        | PermissionSuppressionOutcome::SuppressUntilTtl
                        | PermissionSuppressionOutcome::DowngradeTo(_)
                ) && !scope.is_empty()
                {
                    denied_scopes.insert(scope);
                }
            }
        }
        Err(err) => {
            if !err.to_string().contains("42P01") && !err.to_string().contains("does not exist") {
                let _ = client.terminate().await;
                return WorkspaceDiscoveryReport::default();
            }
        }
    }

    const MAX_DISCOVERED_LOG_WORKSPACES: usize = 64;
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut approved = std::collections::BTreeSet::new();
    let name = crate::azure_log_observer_telemetry::workspace_ref;
    if let Some(ws) = default_ws.filter(|s| is_valid_azure_guid_or_slug(s)) {
        approved.insert(name(ws));
        if !denied_scopes.contains(&ws.to_ascii_lowercase())
            && seen.insert(ws.to_ascii_lowercase())
        {
            out.push(ws.to_string());
        }
    }
    if let Ok(extra_csv) = fdai_contracts::runtime_settings::var("FDAI_MONITOR_WORKSPACE_IDS") {
        for raw in extra_csv.split([',', ';', ' ']).map(str::trim) {
            let low = raw.to_ascii_lowercase();
            approved.insert(name(raw));
            if is_valid_azure_guid_or_slug(raw) && !denied_scopes.contains(&low) && seen.insert(low) && out.len() < MAX_DISCOVERED_LOG_WORKSPACES {
                out.push(raw.to_string());
            }
        }
    }

    let ws_sql = "SELECT COALESCE(properties->'properties'->'properties'->>'customerId', ''), \
                         LOWER(COALESCE(\
                            NULLIF(properties->'properties'->>'providerRef', ''), \
                            CASE WHEN NULLIF(properties->'properties'->>'subscriptionId', '') IS NOT NULL \
                                  AND NULLIF(properties->'properties'->>'resourceGroup', '') IS NOT NULL \
                                  AND NULLIF(properties->>'name', '') IS NOT NULL \
                                 THEN '/subscriptions/' || (properties->'properties'->>'subscriptionId') \
                                   || '/resourceGroups/' || (properties->'properties'->>'resourceGroup') \
                                   || '/providers/Microsoft.OperationalInsights/workspaces/' || (properties->>'name') \
                                 ELSE '' END\
                         )), \
                         LOWER(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccessForQuery', 'enabled')) \
                  FROM ontology_resource \
                  WHERE object_type = 'Resource' \
                    AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
                  ORDER BY updated_at DESC LIMIT 64";
    let allow_private = crate::azure_log_observer_telemetry::allows_private_log_workspaces();
    let mut skipped_private_only_count = 0usize;
    let mut listed_all = false;
    if let Ok(res) = client.simple_query(ws_sql).await {
        listed_all = res.rows.len() < MAX_DISCOVERED_LOG_WORKSPACES;
        for row in &res.rows {
            let cid = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
            let pref = row.get(1).and_then(|v| v.as_deref()).unwrap_or("").trim();
            let pub_q = row.get(2).and_then(|v| v.as_deref()).unwrap_or("enabled").trim();
            if !is_valid_azure_guid_or_slug(cid) {
                continue;
            }
            if pref.is_empty() || envelope.check_arm_scope(pref) != ScopeMembership::InsideEnvelope {
                continue;
            }
            approved.insert(name(cid));
            if denied_scopes.contains(&cid.to_ascii_lowercase()) || denied_scopes.contains(pref) {
                continue;
            }
            if pub_q == "disabled" && !allow_private {
                skipped_private_only_count += 1;
                continue;
            }
            if seen.insert(cid.to_ascii_lowercase()) && out.len() < MAX_DISCOVERED_LOG_WORKSPACES {
                out.push(cid.to_string());
            }
        }
    }
    PgWireClient::checkin_pooled(pg_cfg, client).await;
    WorkspaceDiscoveryReport { queryable: out, skipped_private_only_count, approved: listed_all.then_some(approved) }
}

// `parse_log_analytics_summary` lives in `azure_log_observer_telemetry` for SRP compliance.

/// `controls_judge` says whether the mandatory controls currently read this subscription.
fn parse_activity_log_events(val: &Value, subscription_id: &str, controls_judge: bool) -> Vec<ActivityLogEventItem> {
    let scope_ref = format!("scope-{}", &sha256_hex(subscription_id.as_bytes())[..16]);
    let Some(items) = val.get("value").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter().take(250) {
        let event_id = item
            .get("eventDataId")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if event_id.is_empty() {
            continue;
        }
        let operation = item
            .get("operationName")
            .and_then(|v| v.get("value").or(Some(v)))
            .and_then(Value::as_str)
            .unwrap_or("azure.activity.event")
            .to_string();
        let operation_status = item
            .get("status")
            .and_then(|v| v.get("value").or(Some(v)))
            .and_then(Value::as_str)
            .unwrap_or("Observed")
            .to_string();
        let category = item
            .get("category")
            .and_then(|v| v.get("value").or(Some(v)))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let raw_rid = item
            .get("resourceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let neutral_rid = neutralize_arm_resource_id(raw_rid, &scope_ref);
        let resource_type = item
            .get("resourceType")
            .and_then(|v| v.get("value").or(Some(v)))
            .and_then(Value::as_str)
            .unwrap_or("activity-log")
            .to_ascii_lowercase();
        let timestamp = item
            .get("eventTimestamp")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let level = item
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("Informational")
            .to_string();
        let caller = item
            .get("caller")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let caller_name = item
            .pointer("/claims/xms_mirid")
            .and_then(Value::as_str)
            .and_then(|id| id.rsplit('/').next())
            .filter(|name| name.len() <= 128 && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
            .unwrap_or("")
            .to_string();
        let caller_ip = item
            .pointer("/httpRequest/clientIpAddress")
            .or_else(|| item.get("callerIpAddress"))
            .or_else(|| item.pointer("/properties/callerIpAddress"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let user_agent = item
            .pointer("/httpRequest/headers/User-Agent")
            .or_else(|| item.pointer("/httpRequest/headers/user-agent"))
            .or_else(|| item.pointer("/properties/userAgent"))
            .or_else(|| item.get("userAgent"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(256)
            .collect();
        let correlation_id = item.get("correlationId").and_then(Value::as_str).unwrap_or("").trim().chars().take(128).collect();
        let judged_by_control = controls_judge
            && fdai_domain_core::subscription_security_shield::mandatory_monitoring::is_judged_activity_operation(&operation);
        out.push(ActivityLogEventItem {
            event_id,
            correlation_id,
            judged_by_control,
            operation,
            operation_status,
            category,
            resource_id: neutral_rid,
            resource_type,
            scope_ref: scope_ref.clone(),
            timestamp,
            level,
            caller,
            caller_name,
            caller_ip,
            user_agent,
        });
    }
    out
}

async fn load_saved_scope_subscriptions_from_pg(dsn: &str) -> Vec<String> {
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
    crate::azure_inventory_observer::parse_saved_azure_scope_subscription_ids(raw)
}

fn neutralize_arm_resource_id(raw_rid: &str, scope_ref: &str) -> String {
    if raw_rid.is_empty() {
        return format!("{scope_ref}/activity-log");
    }
    let lower = raw_rid.to_ascii_lowercase();
    if let Some(idx) = lower.find("/resourcegroups/") {
        let tail = &lower[idx + "/resourcegroups/".len()..];
        return format!("{scope_ref}/resource-group/{tail}");
    }
    format!("{scope_ref}/{}", lower.trim_start_matches('/'))
}

fn sha256_hex(bytes: &[u8]) -> String {
    fdai_contracts::digest::sha256_hex_raw(bytes)
}

fn current_unix_secs() -> u64 {
    fdai_contracts::digest::now_unix_secs()
}

fn format_utc_rfc3339_offset_secs(offset_secs: i64) -> String {
    let now = current_unix_secs() as i64;
    let target = (now + offset_secs).max(0) as u64;
    let days_since_epoch = target / 86_400;
    let secs_of_day = target % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days_since_epoch as i64);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Start of the current five minutes. The rates of a sliding window are stored once for each slot, and
/// a later read of the same slot replaces them.
fn five_minute_slot_iso() -> String {
    format_utc_rfc3339_offset_secs(-i64::try_from(current_unix_secs() % 300).unwrap_or(0))
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

#[cfg(test)]
#[path = "azure_log_observer_pg_tests.rs"]
mod pg_tests;
#[cfg(test)]
#[path = "azure_log_observer_tests.rs"]
mod tests;
